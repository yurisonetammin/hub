use super::{chain, clients, flights, journal::Record, prompt, sender::{client_id, parse_client, same_id}, McpHost, MessageReceipt};
use hud_core::{SessionStatus, SessionView};

const RUNNING_CHECK_MS: i64 = 10 * 60 * 1000;
const FOLLOW_UP_AFTER_MS: i64 = 60 * 1000;
const FOLLOW_UP_LATEST_MS: i64 = 6 * 60 * 1000;

impl McpHost {
    pub(super) fn reconcile_queues(&self) {
        clients::claude::sweep(&self.0.directory);
        let sessions = self.delivery_sessions();
        let now = chrono::Utc::now().timestamp_millis();
        let queued: Vec<_> = self.0.journal.lock().unwrap().records.iter()
            .filter(|row| row.receipt.state == "queued")
            .map(|row| row.receipt.clone()).collect();
        for row in queued {
            let Some(session_id) = &row.to else { continue };
            let result = if row.client == "claude" {
                clients::claude::queue_result(&self.0.directory, session_id, &row.id)
            } else if matches!(row.client.as_str(), "codex" | "antigravity") {
                sessions.iter()
                    .find(|session| same_id(session, session_id) && client_id(session.agent) == row.client)
                    .filter(|session| should_promote_queued(&row, session, now))
                    .map(|_| clients::Outcome::success("started"))
            } else {
                parse_client(&row.client).and_then(|client| {
                    if clients::addons::CLIENTS.contains(&client) {
                        clients::addons::queue_result(&self.0.directory, client, session_id, &row.id)
                    } else {
                        super::stop_mailbox::queue_result(&self.0.directory, client, session_id, &row.id)
                    }
                })
            };
            if let Some(outcome) = result {
                let mut row = row;
                row.state = outcome.state.into();
                row.reason = outcome.reason;
                self.0.journal.lock().unwrap().finish(row, None);
            }
        }
        self.follow_and_fly();
    }

    pub(super) fn follow_and_fly(&self) {
        let preferences = self.preferences();
        if !preferences.enabled { return; }
        let sessions = self.delivery_sessions();
        let now = chrono::Utc::now().timestamp_millis();
        let due: Vec<Record> = self.0.journal.lock().unwrap().records.clone();
        for record in &due {
            if matches!(record.receipt.state.as_str(), "failed" | "uncertain" | "expired") { continue; }
            let Some(session_id) = record.receipt.to.as_deref() else { continue; };
            let Some(session) = sessions.iter().find(|session| same_id(session, session_id) && client_id(session.agent) == record.receipt.client) else { continue };
            self.maybe_fly_back(record, session, now, &sessions);
            if !record.asked || record.replied_by.is_some() || record.follows.is_some() || record.receipt.follows.is_some() { continue; }
            if !preferences.allows(&record.receipt.client) {
                self.0.journal.lock().unwrap().patch(&record.receipt.id, |row| row.followed = true);
                continue;
            }
            let taken = matches!(record.receipt.state.as_str(), "started" | "steered");
            let running = session.status == SessionStatus::Running && session.pending_approval_count == 0;
            // A queued message the recipient has not taken is not a finished turn.
            if record.ended_at_ms.is_none() && taken && !running {
                let ended = if session.updated_at_ms >= record.receipt.at_ms { session.updated_at_ms } else { now };
                self.0.journal.lock().unwrap().patch(&record.receipt.id, |row| { if row.ended_at_ms.is_none() { row.ended_at_ms = Some(ended); } });
            }
            let fresh = self.0.journal.lock().unwrap().records.iter().find(|row| row.receipt.id == record.receipt.id).cloned();
            let Some(fresh) = fresh else { continue };
            if !fresh.checked && fresh.ended_at_ms.is_none() && fresh.steered_into.is_none()
                && taken && now.saturating_sub(fresh.receipt.at_ms) >= RUNNING_CHECK_MS && running && chain::can_steer(session)
            {
                self.0.journal.lock().unwrap().patch(&fresh.receipt.id, |row| row.checked = true);
                self.deliver_follow_up(&fresh, session, true, &sessions);
            } else if !fresh.followed {
                if let Some(ended) = fresh.ended_at_ms {
                    let waited = now.saturating_sub(ended);
                    if waited > FOLLOW_UP_LATEST_MS {
                        self.0.journal.lock().unwrap().patch(&fresh.receipt.id, |row| row.followed = true);
                    } else if waited >= FOLLOW_UP_AFTER_MS {
                        self.0.journal.lock().unwrap().patch(&fresh.receipt.id, |row| row.followed = true);
                        self.deliver_follow_up(&fresh, session, false, &sessions);
                    }
                }
            }
        }
    }

    pub(super) fn deliver_follow_up(&self, message: &Record, target: &SessionView, steer: bool, sessions: &[SessionView]) {
        let id = chain::new_id();
        let text = prompt::follow_up(self.language(), &message.receipt.client, &id, &message.receipt.id, steer);
        let from = message.receipt.from.as_deref().and_then(|id| sessions.iter().find(|session| session.id == id));
        let mut row = chain::receipt(message.receipt.from.clone(), Some(target.id.clone()), target.agent, None, message.receipt.depth, if steer { "steer" } else { "queue" });
        row.id = id;
        row.follows = Some(message.receipt.id.clone());
        let mut record = Record::open(row.clone(), row.id.clone(), super::journal::fingerprint(text.trim().as_bytes()), None);
        record.chain = if message.chain.is_empty() { message.receipt.id.clone() } else { message.chain.clone() };
        record.follows = Some(message.receipt.id.clone());
        record.text_hash = record.fingerprint.clone();
        record.answered = true;
        if self.0.journal.lock().unwrap().reserve(record).is_err() { return; }
        let result = clients::send(&self.0.directory, target, &row.id, &text, steer, false, None);
        let _ = self.finish(row, result, from);
    }

    pub(super) fn maybe_fly_back(&self, message: &Record, session: &SessionView, now: i64, sessions: &[SessionView]) {
        if message.answered || message.replied_by.is_some() || message.receipt.from.is_none() { return; }
        if !matches!(message.receipt.state.as_str(), "started" | "steered") { return; }
        if now.saturating_sub(message.receipt.at_ms) > chain::HANDOFF_WINDOW_MS {
            self.0.journal.lock().unwrap().patch(&message.receipt.id, |row| row.answered = true);
            return;
        }
        let preview = session.reply_preview.as_ref().filter(|preview| {
            !preview.dismissed && !preview.text.trim().is_empty()
                && preview.completed_at_ms >= message.receipt.at_ms
                && answer_belongs(session, preview.completed_at_ms, message.receipt.at_ms)
        });
        if session.status != SessionStatus::Running && preview.is_some() {
            self.0.journal.lock().unwrap().patch(&message.receipt.id, |row| row.answered = true);
            if let Some(from) = message.receipt.from.as_deref().and_then(|id| sessions.iter().find(|session| session.id == id)) {
                let from_left = super::chain::sender_on_left(&self.0.journal.lock().unwrap().records, &message.receipt.id, &session.id);
                self.emit_flight(flights::back(&message.receipt.client, &session.id, client_id(from.agent), &from.id, from_left));
            }
        }
    }
}

/// The preview is this message's turn when that turn began at or after the send.
/// Without a duration, a completion before the send was already rejected.
pub(super) fn answer_belongs(session: &SessionView, completed_at_ms: i64, sent_at_ms: i64) -> bool {
    match session.last_duration_ms {
        Some(duration) => completed_at_ms.saturating_sub(duration as i64) + 5_000 >= sent_at_ms,
        None => true,
    }
}

fn should_promote_queued(row: &MessageReceipt, session: &SessionView, now: i64) -> bool {
    if now - row.at_ms > chain::HANDOFF_WINDOW_MS {
        return false;
    }
    super::transcript::turn_started_at(session).is_some_and(|began| began >= row.at_ms.saturating_sub(5_000))
        || (session.status == SessionStatus::Running && session.updated_at_ms >= row.at_ms)
        || session.reply_preview.as_ref().is_some_and(|p| {
            !p.dismissed
                && !p.text.trim().is_empty()
                && p.completed_at_ms >= row.at_ms
                && answer_belongs(session, p.completed_at_ms, row.at_ms)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hud_core::{AgentKind, ReplyPreview, SessionSource};

    fn receipt(client: &str, at_ms: i64) -> MessageReceipt {
        MessageReceipt {
            id: "m-test".into(),
            from: Some("sender".into()),
            to: Some("session-1".into()),
            client: client.into(),
            state: "queued".into(),
            at_ms,
            reason: Some("Waiting".into()),
            reply_to: None,
            depth: 1,
            operation: "queue".into(),
            follows: None,
        }
    }

    fn session(agent: AgentKind, id: &str, at_ms: i64) -> SessionView {
        SessionView::new_base(
            id.into(), agent, "Target".into(), None, None,
            SessionStatus::Idle, String::new(), SessionSource::Hook, at_ms,
        )
    }

    #[test]
    fn codex_and_antigravity_queued_promotion_and_answer_belongs() {
        let at = 1_700_000_000_000_i64;
        let row = receipt("codex", at);
        let mut codex = session(AgentKind::Codex, "nonexistent-codex-session", at - 10_000);
        assert!(!should_promote_queued(&row, &codex, at + 1_000));

        codex.status = SessionStatus::Running;
        codex.updated_at_ms = at;
        assert!(should_promote_queued(&row, &codex, at + 1_000));
        assert!(!should_promote_queued(&row, &codex, at + chain::HANDOFF_WINDOW_MS + 1));

        let ag_row = receipt("antigravity", at);
        let mut ag = session(AgentKind::Antigravity, "antigravity:nonexistent-ag", at - 10_000);
        ag.last_duration_ms = Some(10_000);
        ag.reply_preview = Some(ReplyPreview {
            id: "p1".into(),
            text: "Done".into(),
            completed_at_ms: at + 6_000,
            dismissed: false,
        });
        assert!(answer_belongs(&ag, at + 6_000, at));
        assert!(should_promote_queued(&ag_row, &ag, at + 7_000));

        // Turn began more than 5s before the queued send -> belongs to a previous turn.
        ag.last_duration_ms = Some(20_000);
        assert!(!answer_belongs(&ag, at + 6_000, at));
        assert!(!should_promote_queued(&ag_row, &ag, at + 7_000));

        // Dismissed or blank reply preview does not promote.
        ag.last_duration_ms = None;
        assert!(answer_belongs(&ag, at + 6_000, at));
        if let Some(preview) = &mut ag.reply_preview {
            preview.dismissed = true;
        }
        assert!(!should_promote_queued(&ag_row, &ag, at + 7_000));
    }
}
