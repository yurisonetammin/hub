use super::{checked_in, Outcome};
use crate::mcp::{chain::HANDOFF_WINDOW_MS, sender::same_id, transcript, MessageReceipt};
use hud_core::{AgentKind, SessionView};
use std::{
    collections::HashMap,
    path::Path,
    process::Child,
    sync::Mutex,
    time::{Duration, Instant},
};

const EXIT_GRACE: Duration = Duration::from_secs(10);
const UNCHANGED_PROMPT_RECHECK: Duration = Duration::from_secs(15);

#[derive(Default)]
pub(crate) struct PendingStarts(Mutex<HashMap<String, PendingStart>>);

struct PendingStart {
    child: Option<Child>,
    tracked_at: Instant,
    exited_at: Option<Instant>,
    last_prompt_scan: Option<(i64, Instant)>,
}

impl PendingStarts {
    pub(super) fn track(&self, id: String, child: Child) {
        let mut pending = self.0.lock().unwrap();
        pending.retain(|_, child| child.tracked_at.elapsed().as_millis() < HANDOFF_WINDOW_MS as u128);
        pending.insert(id, PendingStart::new(Some(child)));
    }

    pub(crate) fn poll(
        &self,
        data: &Path,
        row: &MessageReceipt,
        digest: &str,
        sessions: &[SessionView],
        now_ms: i64,
    ) -> Option<Outcome> {
        let id = row.to.as_deref()?;
        let session = sessions.iter().find(|session| {
            session.agent == AgentKind::ClaudeCode
                && same_id(session, id)
        });
        let (scan, exited) = {
            let mut pending = self.0.lock().unwrap();
            let start = pending.entry(id.to_owned()).or_insert_with(|| PendingStart::new(None));
            let scan = session.filter(|session| {
                let revision = session.updated_at_ms;
                let due = start.last_prompt_scan.is_none_or(|(scanned, at)| {
                    scanned != revision || at.elapsed() >= UNCHANGED_PROMPT_RECHECK
                });
                if due { start.last_prompt_scan = Some((revision, Instant::now())); }
                due
            });
            let exited = start.child.as_mut().is_some_and(|child| {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    start.exited_at.get_or_insert_with(Instant::now).elapsed() >= EXIT_GRACE
                } else {
                    false
                }
            });
            (scan, exited)
        };
        let confirmed = scan.or(session.filter(|_| exited))
            .is_some_and(|session| transcript::saw_prompt(session, digest, row.at_ms));
        if confirmed {
            return Some(Outcome {
                reason: Some("Claude Code recorded the initial prompt in this session.".into()),
                ..Outcome::success("started")
            });
        }
        if now_ms.saturating_sub(row.at_ms) >= HANDOFF_WINDOW_MS {
            return Some(Outcome::uncertain("Claude Code did not confirm the initial prompt before the tracking window ended."));
        }
        if exited {
            return Some(Outcome::failed("Claude Code closed before Agent HUD could confirm the initial prompt."));
        }
        (row.state == "awaiting_trust" && checked_in(data, id)).then(checked_in_outcome)
    }

    pub(crate) fn forget(&self, id: &str) {
        self.0.lock().unwrap().remove(id);
    }
}

impl PendingStart {
    fn new(child: Option<Child>) -> Self {
        Self { child, tracked_at: Instant::now(), exited_at: None, last_prompt_scan: None }
    }
}

pub(super) fn checked_in_outcome() -> Outcome {
    Outcome {
        reason: Some("Claude Code opened this session and its plugin checked in. The first message is not confirmed yet.".into()),
        ..Outcome::success("launched")
    }
}
