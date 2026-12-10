use super::{chain, clients, flights, journal::Record, prompt, sender::{client_id, parse_client, plain_id, same_id}, McpHost, MessageReceipt};
use hud_core::{SessionStatus, SessionView};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const RUNNING_CHECK_MS: i64 = 10 * 60 * 1000;
const FOLLOW_UP_AFTER_MS: i64 = 60 * 1000;
const FOLLOW_UP_LATEST_MS: i64 = 6 * 60 * 1000;

/// The prompt tree the Claude cleaning entry last ran under, per prompts
/// directory. `clients::claude::sweep` opens and parses every prompt file it
/// finds, so an unchanged tree is skipped entirely and the poll's read count
/// stays honest (agenthub 16e52532 follow-up: the receipt cache alone did not
/// stop the sweep from re-reading the prompt files every round).
static SWEPT: Mutex<Option<HashMap<PathBuf, Vec<(String, u64, i64)>>>> = Mutex::new(None);

/// What one polling round actually opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PollReads {
    /// Receipt files the cached reader opened this round.
    pub receipts: u64,
    /// Prompt files the Claude cleaning entry opened this round.
    pub swept: u64,
}

/// Stat-only signature of the Claude prompt tree: every file's path, length
/// and modified time. No file is opened.
fn prompts_stamp(prompts: &Path) -> Vec<(String, u64, i64)> {
    let mut entries = Vec::new();
    let Ok(folders) = std::fs::read_dir(prompts) else { return entries };
    for folder in folders.flatten() {
        let Ok(files) = std::fs::read_dir(folder.path()) else { continue };
        for file in files.flatten() {
            let Ok(meta) = file.metadata() else { continue };
            let modified = meta.modified().ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|age| age.as_millis() as i64)
                .unwrap_or(0);
            entries.push((file.path().to_string_lossy().into_owned(), meta.len(), modified));
        }
    }
    entries.sort();
    entries
}

/// Runs the Claude cleaning entry only when the prompt tree moved since the
/// last round, and returns how many prompt files it opened: `.cancel` markers
/// are stat-only for the sweep, every other file is opened and parsed.
fn sweep_prompts(directory: &Path) -> u64 {
    let prompts = directory.join("claude-channel").join("prompts");
    let before = prompts_stamp(&prompts);
    let mut swept = SWEPT.lock().unwrap();
    let known = swept.get_or_insert_with(HashMap::new);
    if known.get(&prompts).is_some_and(|stamp| *stamp == before) {
        return 0;
    }
    let opened = before.iter().filter(|(name, _, _)| !name.ends_with(".cancel")).count() as u64;
    clients::claude::sweep(directory);
    known.insert(prompts, prompts_stamp(&directory.join("claude-channel").join("prompts")));
    opened
}

impl McpHost {
    pub(super) fn reconcile_queues(&self) {
        let receipts_before = self.0.journal.lock().unwrap().receipt_reads();
        let swept = sweep_prompts(&self.0.directory);
        let sessions = self.delivery_sessions();
        let kimi_enabled = self.preferences().kimi_desktop_delivery;
        let now = chrono::Utc::now().timestamp_millis();
        self.reconcile_claude_starts(&sessions, now);
        let queued: Vec<_> = self.0.journal.lock().unwrap().records.iter()
            .filter(|row| row.receipt.state == "queued")
            .map(|row| (row.receipt.clone(), row.text_hash.clone())).collect();
        let mut polled_receipts: HashSet<PathBuf> = HashSet::new();
        for (row, digest) in queued {
            let Some(session_id) = &row.to else { continue };
            let gate = self.gate(session_id);
            let _held = gate.lock().unwrap();
            if !self.0.journal.lock().unwrap().records.iter().any(|record| record.receipt.id == row.id && record.receipt.state == "queued") {
                continue;
            }
            // A receipt file is read again only once it changed: until its
            // expiry, or a taken stamp plus the shortest re-check window, the
            // cached read stands in and the client is not asked.
            let receipt = receipt_path(&self.0.directory, &row);
            if let Some(path) = receipt.as_ref() {
                polled_receipts.insert(path.clone());
                let due = self.0.journal.lock().unwrap().receipt_due_at(path, now);
                if due.is_some_and(|at| now < at) { continue; }
            }
            let result = if row.client == "claude" {
                clients::claude::queue_result(&self.0.directory, session_id, &row.id)
            } else if row.client == "kimi" && session_id.starts_with("kimi:kap:") {
                if kimi_enabled && clients::kimi::confirmed(session_id, &row.id) {
                    Some(clients::Outcome::success("started"))
                } else {
                    (now.saturating_sub(row.at_ms) > chain::HANDOFF_WINDOW_MS)
                        .then(|| clients::Outcome::uncertain("Kimi Code Desktop has not confirmed reading the queued prompt."))
                }
            } else if row.client == "codex" {
                sessions.iter()
                    .find(|session| same_id(session, session_id) && client_id(session.agent) == row.client)
                    .filter(|session| should_promote_queued(&row, session, &digest))
                    .map(|_| clients::Outcome::success("started"))
                    .or_else(|| (now.saturating_sub(row.at_ms) > chain::HANDOFF_WINDOW_MS)
                        .then(|| clients::Outcome::uncertain("Codex kept the prompt in its queue. Agent HUD has no matching delivery confirmation.")))
            } else {
                parse_client(&row.client).and_then(|client| {
                    if clients::addons::CLIENTS.contains(&client) {
                        clients::addons::queue_result(&self.0.directory, client, session_id, &row.id)
                            .or_else(|| clients::cli_native::queue_result(&self.0.directory, client, session_id, &row.id))
                    } else if clients::cli_native::supports(client) {
                        clients::cli_native::queue_result(&self.0.directory, client, session_id, &row.id)
                            .or_else(|| super::stop_mailbox::queue_result(&self.0.directory, client, session_id, &row.id))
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
        self.0.journal.lock().unwrap().retain_receipts(&polled_receipts);
        self.follow_and_fly(&sessions);
        let reads = PollReads {
            receipts: self.0.journal.lock().unwrap().receipt_reads() - receipts_before,
            swept,
        };
        tracing::debug!(receipts = reads.receipts, swept = reads.swept, "message poll round");
    }

    fn reconcile_claude_starts(&self, sessions: &[SessionView], now_ms: i64) {
        let pending: Vec<_> = self.0.journal.lock().unwrap().records.iter()
            .filter(|record| record.receipt.client == "claude" && record.receipt.operation == "start"
                && matches!(record.receipt.state.as_str(), "launched" | "awaiting_trust"))
            .map(|record| (record.receipt.clone(), record.text_hash.clone()))
            .collect();
        for (row, digest) in pending {
            let Some(id) = row.to.as_deref() else { continue; };
            let gate = self.gate(id);
            let _gate = gate.lock().unwrap();
            let Some(outcome) = self.0.claude_starts.poll(&self.0.directory, &row, &digest, sessions, now_ms) else { continue; };
            let sender = row.from.as_deref().and_then(|id| sessions.iter().find(|session| same_id(session, id)));
            let session_id = id.to_owned();
            let receipt = self.finish(row, outcome, sender);
            if !matches!(receipt.state.as_str(), "launched" | "awaiting_trust") {
                self.0.claude_starts.forget(&session_id);
            }
        }
    }

    fn follow_and_fly(&self, sessions: &[SessionView]) {
        let preferences = self.preferences();
        if !preferences.enabled { return; }
        let now = chrono::Utc::now().timestamp_millis();
        let due: Vec<Record> = self.0.journal.lock().unwrap().records.clone();
        for record in &due {
            if matches!(record.receipt.state.as_str(), "failed" | "uncertain" | "expired" | "cancelled" | "awaiting_pickup" | "picked_up") { continue; }
            let Some(session_id) = record.receipt.to.as_deref() else { continue; };
            let Some(session) = sessions.iter().find(|session| same_id(session, session_id) && client_id(session.agent) == record.receipt.client) else { continue };
            self.maybe_fly_back(record, session, now, sessions);
            if !record.asked || record.replied_by.is_some() || record.follows.is_some() || record.receipt.follows.is_some() { continue; }
            if !self.delivery_enabled(session, &preferences) {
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
                && taken && now.saturating_sub(fresh.receipt.at_ms) >= RUNNING_CHECK_MS
                && running && clients::permits_steer(session, &preferences) && chain::can_steer(session)
            {
                self.0.journal.lock().unwrap().patch(&fresh.receipt.id, |row| row.checked = true);
                self.deliver_follow_up(&fresh, session, true, sessions);
            } else if !fresh.followed {
                if let Some(ended) = fresh.ended_at_ms {
                    let waited = now.saturating_sub(ended);
                    if waited > FOLLOW_UP_LATEST_MS {
                        self.0.journal.lock().unwrap().patch(&fresh.receipt.id, |row| row.followed = true);
                    } else if waited >= FOLLOW_UP_AFTER_MS {
                        self.0.journal.lock().unwrap().patch(&fresh.receipt.id, |row| row.followed = true);
                        self.deliver_follow_up(&fresh, session, false, sessions);
                    }
                }
            }
        }
    }

    pub(super) fn deliver_follow_up(&self, message: &Record, target: &SessionView, steer: bool, sessions: &[SessionView]) {
        let preferences = self.preferences();
        if !preferences.enabled || !self.delivery_enabled(target, &preferences) { return; }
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
        let gate = self.gate(&target.id);
        let _held = gate.lock().unwrap();
        if self.0.journal.lock().unwrap().reserve(record).is_err() { return; }
        let result = clients::send(&self.0.directory, target, &row.id, &text, steer, false, None, &preferences);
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

fn should_promote_queued(row: &MessageReceipt, session: &SessionView, digest: &str) -> bool {
    super::transcript::saw_prompt(session, digest, row.at_ms)
}

/// The receipt file a queued row polls, when its client reports through one:
/// the layouts mirror the client modules (Claude channel, add-on prompts, stop
/// mailbox). A mismatch only means the cached read does not hit and the client
/// is asked as before; Kimi and Codex report without receipt files.
fn receipt_path(directory: &Path, row: &MessageReceipt) -> Option<PathBuf> {
    if !plain_id(&row.id) { return None; }
    let session = row.to.as_deref()?;
    if row.client == "claude" {
        let session = session.strip_prefix("claude:").unwrap_or(session);
        return plain_id(session)
            .then(|| directory.join("claude-channel").join("prompts").join(session).join(format!("{}.json", row.id)));
    }
    if row.client == "codex" || row.client == "kimi" { return None; }
    let client = parse_client(&row.client)?;
    let prefix = format!("{}:", client_id(client));
    let session = session.strip_prefix(&prefix).unwrap_or(session);
    if !plain_id(session) { return None; }
    if let Some(cli_path) = clients::cli_native::receipt_path(directory, client, session, &row.id) {
        if cli_path.is_file() { return Some(cli_path); }
    }
    if clients::addons::CLIENTS.contains(&client) {
        Some(directory.join("addons").join(client_id(client)).join("prompts").join(session).join(format!("{}.json", row.id)))
    } else if hud_platform_win::stop_delivery::stop_limit(client).is_some() {
        Some(directory.join("stop-mailbox").join(client_id(client)).join(session).join(format!("{}.json", row.id)))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::journal::{write_private_json, Journal};
    use hud_core::{AgentKind, ReplyPreview, SessionSource};
    use serde_json::json;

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
    fn unrelated_turn_never_confirms_a_queued_codex_message() {
        let at = 1_700_000_000_000_i64;
        let row = receipt("codex", at);
        let mut codex = session(AgentKind::Codex, "nonexistent-codex-session", at - 10_000);
        codex.status = SessionStatus::Running;
        codex.updated_at_ms = at;
        codex.last_duration_ms = Some(10_000);
        codex.reply_preview = Some(ReplyPreview {
            id: "p1".into(),
            text: "Done".into(),
            completed_at_ms: at + 6_000,
            dismissed: false,
        });
        assert!(answer_belongs(&codex, at + 6_000, at));
        assert!(!should_promote_queued(&row, &codex, "unmatched"));
        codex.last_duration_ms = Some(20_000);
        assert!(!answer_belongs(&codex, at + 6_000, at));
    }

    fn queued_row(client: &str, to: &str) -> MessageReceipt {
        MessageReceipt {
            id: "m-fixture".into(),
            from: None,
            to: Some(to.into()),
            client: client.into(),
            state: "queued".into(),
            at_ms: chrono::Utc::now().timestamp_millis(),
            reason: None,
            reply_to: None,
            depth: 1,
            operation: "queue".into(),
            follows: None,
        }
    }

    /// A receipt file is opened once, and again only once it moved on disk;
    /// deletion forgets the cache and a recreated file is read fresh.
    #[test]
    fn unchanged_receipt_files_are_not_read_again() {
        let directory = crate::test_support::TempDir::new().unwrap();
        let data = directory.path().join("mcp");
        let mut journal = Journal::load(data.clone());
        let now = chrono::Utc::now().timestamp_millis();
        let row = queued_row("claude", "claude:fixt");
        let path = receipt_path(&data, &row).expect("claude receipt path");
        let folder = path.parent().unwrap().to_path_buf();
        write_private_json(&folder, &format!("{}.json", row.id), &json!({
            "id": row.id, "text": "hi", "at": now, "expiresAt": now + 3_600_000, "asUser": false,
        })).unwrap();

        let due = journal.receipt_due_at(&path, now).unwrap();
        assert!(now < due && due <= now + 3_600_000, "waiting until expiry");
        assert_eq!(journal.receipt_due_at(&path, now), Some(due), "kept as read");
        assert_eq!(journal.receipt_reads(), 1, "no second open while unchanged");

        // The plugin takes it: the file moved, so the next round reads again
        // and re-checks at the shortest taken window.
        write_private_json(&folder, &format!("{}.json", row.id), &json!({"takenAt": now})).unwrap();
        let due = journal.receipt_due_at(&path, now).unwrap();
        assert!(due <= now + 8_500, "a taken receipt re-checks at 8 s");
        assert_eq!(journal.receipt_reads(), 2);

        // Deleted: forgotten. Recreated: read fresh.
        std::fs::remove_file(&path).unwrap();
        assert_eq!(journal.receipt_due_at(&path, now), None);
        assert_eq!(journal.receipt_due_at(&path, now), None);
        assert_eq!(journal.receipt_reads(), 2, "a missing file is not opened");
        journal.retain_receipts(&HashSet::new());
        write_private_json(&folder, &format!("{}.json", row.id), &json!({"id": row.id, "takenAt": now})).unwrap();
        assert!(journal.receipt_due_at(&path, now).is_some());
        assert_eq!(journal.receipt_reads(), 3);
    }

    /// Withdrawal and a confirmation that arrives late still resolve exactly
    /// through the real client reader, one round after the file moved.
    #[test]
    fn a_changed_receipt_is_visible_on_the_next_round() {
        let directory = crate::test_support::TempDir::new().unwrap();
        let data = directory.path().join("mcp");
        let mut journal = Journal::load(data.clone());
        let now = chrono::Utc::now().timestamp_millis();
        let row = queued_row("claude", "claude:session-1");
        let path = receipt_path(&data, &row).expect("claude receipt path");
        let folder = path.parent().unwrap().to_path_buf();
        let name = format!("{}.json", row.id);
        write_private_json(&folder, &name, &json!({
            "id": row.id, "text": "hi", "at": now, "expiresAt": now + 3_600_000, "asUser": false,
        })).unwrap();
        assert!(journal.receipt_due_at(&path, now).unwrap() > now);
        assert_eq!(clients::claude::queue_result(&data, "claude:session-1", &row.id), None);

        // Withdrawn by the plugin: the file moved, the client is asked again.
        write_private_json(&folder, &name, &json!({"cancelledAt": now})).unwrap();
        assert_eq!(journal.receipt_due_at(&path, now), Some(now));
        assert_eq!(clients::claude::queue_result(&data, "claude:session-1", &row.id).unwrap().state, "failed");

        // A confirmation that arrives late: taken long enough ago is uncertain.
        write_private_json(&folder, &name, &json!({"takenAt": now - 61_000})).unwrap();
        assert!(journal.receipt_due_at(&path, now).unwrap() <= now);
        assert_eq!(clients::claude::queue_result(&data, "claude:session-1", &row.id).unwrap().state, "uncertain");
    }

    /// Codex and Kimi rows report without receipt files and are never skipped;
    /// add-on and stop-mailbox rows map onto their real layouts.
    #[test]
    fn receipt_paths_match_the_client_layouts() {
        let directory = crate::test_support::TempDir::new().unwrap();
        let data = directory.path().join("mcp");
        assert_eq!(receipt_path(&data, &queued_row("codex", "codex-x")), None);
        assert_eq!(receipt_path(&data, &queued_row("kimi", "kimi:kap:x")), None);
        let deepseek = receipt_path(&data, &queued_row("deepseek", "deepseek:fixt")).unwrap();
        assert!(deepseek.starts_with(data.join("addons").join("deepseek").join("prompts")));
        let zcode = receipt_path(&data, &queued_row("zcode", "zcode:fixt")).unwrap();
        assert!(zcode.starts_with(data.join("stop-mailbox").join("zcode").join("fixt")));
        let claude = receipt_path(&data, &queued_row("claude", "claude:fixt")).unwrap();
        assert!(claude.starts_with(data.join("claude-channel").join("prompts").join("fixt")));
    }

    fn waiting_body(id: &str, now: i64, expires_at: i64) -> serde_json::Value {
        json!({"id": id, "text": "hi", "at": now, "expiresAt": expires_at, "asUser": false})
    }

    /// The poll's read count has to include the cleaning entry: the sweep opens
    /// and parses every prompt file it finds, so a round that left it out
    /// reported "nothing was read" while the prompt files were read again.
    #[test]
    fn the_cleaning_entry_is_measured_and_skipped_while_the_tree_is_unchanged() {
        let directory = crate::test_support::TempDir::new().unwrap();
        let data = directory.path().join("mcp");
        let folder = data.join("claude-channel").join("prompts").join("fixt");
        let now = chrono::Utc::now().timestamp_millis();
        for index in 0..3 {
            write_private_json(&folder, &format!("old-{index}.json"), &json!({
                "id": format!("old-{index}"), "takenAt": now - 120_000,
            })).unwrap();
        }
        write_private_json(&folder, "marker.cancel", &json!({"id": "marker"})).unwrap();

        // Every prompt file is opened once; the `.cancel` marker is stat-only.
        assert_eq!(sweep_prompts(&data), 3, "the entry opens each prompt file");
        assert!(!folder.join("old-0.json").exists(), "settled prompts are dropped");
        assert!(folder.join("marker.cancel").exists(), "a fresh marker stays");

        // A prompt that only becomes droppable once it is a minute old.
        write_private_json(&folder, "aging.json", &json!({"id": "aging", "takenAt": now - 59_000})).unwrap();
        assert_eq!(sweep_prompts(&data), 1, "the tree moved, so the entry runs");
        assert!(folder.join("aging.json").exists(), "not a minute old yet");

        // Nothing moved on disk, so the entry is not called: the file that is
        // now old enough to be dropped survives, which is only possible when
        // no prompt file was read this round.
        std::thread::sleep(std::time::Duration::from_millis(1_500));
        assert_eq!(sweep_prompts(&data), 0, "an unchanged tree costs no prompt reads");
        assert!(folder.join("aging.json").exists(), "the cleaning entry did not read it");

        // The gate is not a one-way door: a new file brings the entry back.
        write_private_json(&folder, "late.json", &json!({"id": "late", "takenAt": now - 120_000})).unwrap();
        assert_eq!(sweep_prompts(&data), 2);
        assert!(!folder.join("late.json").exists(), "the entry ran again");
    }

    /// A rewrite that keeps the byte length identical still moves the file, so
    /// the cached read may not stand in for it.
    #[test]
    fn a_same_length_replacement_is_opened_again() {
        let directory = crate::test_support::TempDir::new().unwrap();
        let data = directory.path().join("mcp");
        let mut journal = Journal::load(data.clone());
        let now = chrono::Utc::now().timestamp_millis();
        let row = queued_row("claude", "claude:session-1");
        let path = receipt_path(&data, &row).expect("claude receipt path");
        let folder = path.parent().unwrap().to_path_buf();
        let name = format!("{}.json", row.id);
        write_private_json(&folder, &name, &waiting_body(&row.id, now, now + 3_600_000)).unwrap();
        let length = std::fs::metadata(&path).unwrap().len();
        assert!(journal.receipt_due_at(&path, now).unwrap() > now);
        assert_eq!(journal.receipt_reads(), 1);

        // The prompt expired: identical byte length, different outcome.
        std::thread::sleep(std::time::Duration::from_millis(5));
        write_private_json(&folder, &name, &waiting_body(&row.id, now, now - 1)).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), length, "same-length replacement");
        assert_eq!(journal.receipt_due_at(&path, now), Some(now - 1), "the cached read must not stand in");
        assert_eq!(journal.receipt_reads(), 2, "a same-length replacement is opened again");
        assert_eq!(clients::claude::queue_result(&data, "claude:session-1", &row.id).unwrap().state, "failed");
    }

    /// A vanished receipt is not opened, and a recreated one under the same
    /// name is read fresh even though the cache still knew the path.
    #[test]
    fn a_deleted_and_recreated_receipt_is_read_fresh() {
        let directory = crate::test_support::TempDir::new().unwrap();
        let data = directory.path().join("mcp");
        let mut journal = Journal::load(data.clone());
        let now = chrono::Utc::now().timestamp_millis();
        let row = queued_row("claude", "claude:session-1");
        let path = receipt_path(&data, &row).expect("claude receipt path");
        let folder = path.parent().unwrap().to_path_buf();
        let name = format!("{}.json", row.id);
        write_private_json(&folder, &name, &waiting_body(&row.id, now, now + 3_600_000)).unwrap();
        assert!(journal.receipt_due_at(&path, now).unwrap() > now);
        assert_eq!(journal.receipt_reads(), 1);

        std::fs::remove_file(&path).unwrap();
        assert_eq!(journal.receipt_due_at(&path, now), None, "a vanished receipt is not opened");
        assert_eq!(journal.receipt_reads(), 1, "a missing file costs no open");

        // Recreated under the same name with a decision the cache never saw.
        write_private_json(&folder, &name, &json!({"cancelledAt": now})).unwrap();
        assert_eq!(journal.receipt_due_at(&path, now), Some(now));
        assert_eq!(journal.receipt_reads(), 2, "the recreated file is read fresh");
        assert_eq!(clients::claude::queue_result(&data, "claude:session-1", &row.id).unwrap().state, "failed");

        // Recreated once more with the original waiting body: still read.
        write_private_json(&folder, &name, &waiting_body(&row.id, now, now + 3_600_000)).unwrap();
        assert!(journal.receipt_due_at(&path, now).unwrap() > now);
        assert_eq!(journal.receipt_reads(), 3);
    }

    /// Expiry is a clock event, not a file event: the receipt becomes due
    /// without a second open, and an already expired one reports the failure.
    #[test]
    fn an_expiring_receipt_becomes_due_without_another_open() {
        let directory = crate::test_support::TempDir::new().unwrap();
        let data = directory.path().join("mcp");
        let mut journal = Journal::load(data.clone());
        let now = chrono::Utc::now().timestamp_millis();
        let row = queued_row("claude", "claude:session-1");
        let path = receipt_path(&data, &row).expect("claude receipt path");
        let folder = path.parent().unwrap().to_path_buf();
        let name = format!("{}.json", row.id);
        write_private_json(&folder, &name, &waiting_body(&row.id, now, now + 1_000)).unwrap();
        assert!(journal.receipt_due_at(&path, now).unwrap() > now, "not due before the expiry");
        assert_eq!(journal.receipt_reads(), 1);

        let later = now + 1_001;
        assert!(journal.receipt_due_at(&path, later).unwrap() <= later, "due once it expired");
        assert_eq!(journal.receipt_reads(), 1, "the clock moving costs no extra open");

        // A receipt that expired before the poll ever saw it is due at once.
        write_private_json(&folder, &name, &waiting_body(&row.id, now, now - 1)).unwrap();
        assert_eq!(journal.receipt_due_at(&path, now), Some(now - 1));
        assert_eq!(clients::claude::queue_result(&data, "claude:session-1", &row.id).unwrap().state, "failed");
    }

    /// A taken receipt re-checks at the shortest client window, and a
    /// confirmation that arrives after that window is still picked up.
    #[test]
    fn a_late_confirmation_is_picked_up_on_the_next_round() {
        let directory = crate::test_support::TempDir::new().unwrap();
        let data = directory.path().join("mcp");
        let mut journal = Journal::load(data.clone());
        let now = chrono::Utc::now().timestamp_millis();
        let row = queued_row("claude", "claude:session-1");
        let path = receipt_path(&data, &row).expect("claude receipt path");
        let folder = path.parent().unwrap().to_path_buf();
        let name = format!("{}.json", row.id);
        write_private_json(&folder, &name, &waiting_body(&row.id, now, now + 3_600_000)).unwrap();
        assert!(journal.receipt_due_at(&path, now).unwrap() > now);
        assert_eq!(journal.receipt_reads(), 1);

        // Taken but not confirmed: the cache re-checks at 8 s, not before.
        write_private_json(&folder, &name, &json!({"id": row.id, "takenAt": now})).unwrap();
        assert_eq!(journal.receipt_due_at(&path, now), Some(now + 8_000));
        assert_eq!(journal.receipt_reads(), 2);
        assert!(journal.receipt_due_at(&path, now + 8_000).unwrap() <= now + 8_000);

        // The confirmation arrives late, long after the window: the file moved
        // again, so the next round reads it and the client reports the start.
        write_private_json(&folder, &name, &json!({"id": row.id, "startedAt": now - 61_000})).unwrap();
        assert_eq!(journal.receipt_due_at(&path, now), Some(now));
        assert_eq!(journal.receipt_reads(), 3);
        assert_eq!(clients::claude::queue_result(&data, "claude:session-1", &row.id).unwrap().state, "started");
    }
}
