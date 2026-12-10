use super::{clients, commit::Commit, directory_exists, flights, journal::fingerprint, prompt::{self, Composed, Language}, sender::{client_id, plain_id, same_id}, transcript, McpHost, MessageReceipt};
use super::journal::Record;
use hud_core::{AgentKind, SessionSource, SessionStatus, SessionView};
use serde::Deserialize;
use serde_json::json;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub(super) const HANDOFF_WINDOW_MS: i64 = 2 * 60 * 60 * 1000;

pub(super) fn commit_of(sender: &SessionView) -> Option<Commit> {
    sender.cwd.as_deref().filter(|cwd| !cwd.is_empty()).and_then(|cwd| super::commit::read(Path::new(cwd)))
}

pub(super) fn render(language: Language, sender: &SessionView, to_client: &str, row: &MessageReceipt, text: &str, ask: bool, steer: bool, steer_on_own: bool, revision: Option<&Commit>, plain: bool) -> String {
    prompt::compose(Composed { language, sender, to_client, id: &row.id, reply_to: row.reply_to.as_deref(), text, ask, steer, steer_on_own, commit: revision, plain })
}

pub(super) fn shape(preferences: &super::preferences::Preferences, steer: bool, require_reply: bool, is_reply: bool) -> (bool, bool) {
    use super::preferences::Replies;
    let ask = match preferences.replies {
        Replies::Never => false,
        Replies::WhenNeeded => require_reply,
        Replies::Always => !is_reply || require_reply,
    };
    let plain = preferences.as_user && !steer && !(require_reply && ask);
    (plain, if plain { false } else { ask })
}

pub(super) fn can_steer(session: &SessionView) -> bool {
    session.status == SessionStatus::Running && session.pending_approval_count == 0
        && ((session.agent == AgentKind::Codex && clients::codex::owner_available())
            || session.agent == AgentKind::DeepSeek)
}

/// The recipient is still inside the turn that sent `sent`: that turn began
/// at or before the message. A later turn is a new task and must not be steered.
pub(super) fn same_turn(target: &SessionView, sent: &Record) -> bool {
    if !can_steer(target) { return false; }
    transcript::turn_started_at(target).is_some_and(|began| began <= sent.receipt.at_ms)
}

pub(super) fn steer_reason(session: &SessionView, reachable: Option<bool>) -> (bool, &'static str) {
    if !matches!(session.agent, AgentKind::Codex | AgentKind::DeepSeek) {
        return (false, "This client takes a queued message, not a steer.");
    }
    if session.pending_approval_count != 0 || matches!(session.status, SessionStatus::WaitingApproval | SessionStatus::WaitingInput) {
        return (false, "That session waits on an approval or a question, so a steer would be refused.");
    }
    if session.status != SessionStatus::Running {
        return (false, "No turn is in progress; a steer would be refused.");
    }
    if session.agent == AgentKind::Codex && !clients::codex::owner_available() {
        return (false, "This Codex app does not take a steer. Send it with delivery queue.");
    }
    if reachable == Some(false) {
        return (false, "The session is not reachable, so a steer would be refused.");
    }
    (true, "A turn is in progress; a steer goes into it.")
}

pub(super) fn receipt(from: Option<String>, to: Option<String>, client: AgentKind, reply_to: Option<String>, depth: u32, operation: &str) -> MessageReceipt {
    MessageReceipt { id: new_id(), from, to, client: client_id(client).to_owned(), state: "uncertain".to_owned(),
        at_ms: chrono::Utc::now().timestamp_millis(), reason: Some("The client has not confirmed acceptance.".to_owned()),
        reply_to, depth, operation: operation.to_owned(), follows: None }
}

pub(super) fn sender_on_left(records: &[Record], message_id: &str, session: &str) -> bool {
    let Some(row) = records.iter().find(|row| row.receipt.id == message_id) else { return true };
    let origin = if row.chain.is_empty() { row.receipt.id.as_str() } else { row.chain.as_str() };
    records.iter().find(|row| row.receipt.id == origin)
        .and_then(|row| row.receipt.from.as_deref())
        .map(|from| from == session)
        .unwrap_or(true)
}

pub(super) fn chain_depth(records: &[Record], sender: &SessionView, turn: Option<&str>, limit: Option<u32>, reply: Option<&Record>) -> Result<(u32, String), String> {
    let prompt = transcript::latest_prompt(sender);
    let mut parent = continuing(records, sender, prompt.as_deref(), turn);
    // No transcript to read (Cursor, TRAE, WorkBuddy, and the others): a reply
    // still continues the message it answers, even when that session is idle
    // or the handoff is older than the two-hour window.
    if parent.is_none() && prompt.is_none() {
        parent = reply;
    }
    let depth = parent.map(|row| row.receipt.depth).unwrap_or(0).saturating_add(1);
    if let Some(limit) = limit {
        if depth > limit {
            return Err(format!("The agent delivery chain reached {limit} passes. Start a new handoff after user input."));
        }
    }
    let chain = parent.map(|row| if row.chain.is_empty() { row.receipt.id.clone() } else { row.chain.clone() }).unwrap_or_default();
    Ok((depth, chain))
}

fn continuing<'a>(records: &'a [Record], sender: &SessionView, prompt: Option<&str>, turn: Option<&str>) -> Option<&'a Record> {
    let received: Vec<&Record> = records.iter().rev().filter(|row| {
        row.receipt.to.as_deref() == Some(sender.id.as_str()) && row.receipt.state != "failed"
    }).collect();
    let by_prompt = prompt.and_then(|prompt| received.iter().copied().find(|row| prompt_matches(prompt, row)));
    let by_steer = turn.and_then(|turn| received.iter().copied().find(|row| row.steered_into.as_deref() == Some(turn)));
    match (prompt.is_some(), by_prompt, by_steer) {
        (true, None, None) => None,
        (_, Some(prompt_parent), Some(steered)) => Some(if steered.receipt.depth >= prompt_parent.receipt.depth { steered } else { prompt_parent }),
        (_, parent, steered) => parent.or(steered).or_else(|| if prompt.is_some() { None } else { legacy_inbound(records, sender, turn) }),
    }
}

fn prompt_matches(prompt: &str, row: &Record) -> bool {
    if prompt.contains(&row.receipt.id) { return true; }
    let hash = fingerprint(prompt.trim().as_bytes());
    !row.text_hash.is_empty() && hash == row.text_hash
}

fn legacy_inbound<'a>(records: &'a [Record], sender: &SessionView, turn: Option<&str>) -> Option<&'a Record> {
    let cutoff = chrono::Utc::now().timestamp_millis() - HANDOFF_WINDOW_MS;
    records.iter().rev().find(|row| {
        row.receipt.to.as_deref() == Some(&sender.id) && row.receipt.at_ms >= cutoff && row.receipt.state != "failed" &&
        match (&row.destination_turn, turn) {
            (Some(destination), Some(turn)) => destination == turn || row.steered_into.as_deref() == Some(turn),
            _ => matches!(sender.status, SessionStatus::Running | SessionStatus::WaitingInput | SessionStatus::WaitingApproval)
                && row.receipt.at_ms <= sender.updated_at_ms.saturating_add(30_000),
        }
    })
}

pub(super) fn resolve_target<'a>(sessions: &'a [SessionView], to: &str) -> Result<&'a SessionView, String> {
    let mut matches = sessions.iter().filter(|session| session.source != SessionSource::Simulated &&
        session.parent_session_id.is_none() && same_id(session, to));
    match (matches.next(), matches.next()) {
        (Some(target), None) => Ok(target),
        (Some(_), Some(_)) => Err("That session id is ambiguous. Select a complete id from list_sessions.".into()),
        _ => Err("The recipient session is no longer available in Agent HUD.".into()),
    }
}

pub(super) fn offered_folders(configured: &[String], sender: Option<&SessionView>) -> Vec<PathBuf> {
    let mut offered = Vec::new();
    for cwd in sender.and_then(|session| session.cwd.as_deref()).into_iter()
        .chain(configured.iter().map(String::as_str)).filter_map(|cwd| directory_exists(Path::new(cwd))) {
        if !offered.contains(&cwd) { offered.push(cwd); }
    }
    offered
}

pub(super) fn validate_text(text: &str) -> Result<(), String> {
    if text.trim().is_empty() || text.chars().count() > 40_000 || text.contains('\0') {
        return Err("Enter a message of 1 to 40,000 characters.".into());
    }
    if text.trim_start().starts_with('/') { return Err("Client slash commands are unavailable through Agent HUD messaging.".into()); }
    if text.trim_start().starts_with("[Agent HUD") { return Err("Message text may not impersonate an Agent HUD source label.".into()); }
    Ok(())
}

pub(super) fn valid_model(model: &str) -> bool {
    (1..=160).contains(&model.len()) && !model.starts_with('-') &&
        model.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b':' | b'.' | b'-' | b'_'))
}

pub(super) fn new_id() -> String { format!("m-{}", Uuid::new_v4().simple()) }

/// A new session the HUD composer asks for. It travels in the target string
/// of the send command the composer already has, which takes no separate
/// arguments; a session id never starts with `{`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct HudStart {
    kind: String,
    client: String,
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    reasoning_effort: Option<String>,
    /// A level the channel that starts the session offers; none leaves the
    /// client to its own default.
    #[serde(default)]
    permission: Option<String>,
    request_id: String,
}

/// What the HUD composer reads and does: the sessions it may reach, the ones
/// it may start, the message it sends and the turn it stops.
impl McpHost {
    pub fn user_sessions(&self) -> serde_json::Value {
        let sessions = self.delivery_sessions();
        let preferences = self.preferences();
        let mut listed = self.list(&sessions, None);
        super::session_labels::apply(&mut listed, &self.0.directory);
        // A stop control appears only where Agent HUD has a verified route
        // for that session's client, so the composer cannot offer one that
        // would be refused.
        let stops: Vec<_> = sessions.iter()
            .filter_map(|session| clients::stop_control(&self.0.directory, session).map(|control| (session.id.clone(), control)))
            .collect();
        for row in listed["sessions"].as_array_mut().into_iter().flatten() {
            if let Some((_, control)) = row["id"].as_str().and_then(|id| stops.iter().find(|(session, _)| session == id)) {
                row["stop"] = control.clone();
            }
        }
        // A permission level is offered only where the channel that starts
        // the session takes one, so no control is offered for the rest.
        for (id, offer) in listed["startFolders"].as_object_mut().into_iter().flatten() {
            let levels = clients::START_CLIENTS.iter().copied().find(|client| clients::start_id(*client) == id)
                .map(clients::permission_levels).unwrap_or_default();
            if !levels.is_empty() { offer["permissions"] = json!(levels); }
        }
        // Kimi Code's two identities are recorded apart from each other: the
        // desktop app's own sessions go over its local KAP server, the
        // command line's over the Windows completion hook. Whether the
        // desktop app's server answers is a third, separate answer.
        listed["kimiCode"] = json!({
            "desktopDelivery": preferences.kimi_desktop_delivery,
            "desktopServer": preferences.kimi_desktop_delivery.then(clients::kimi::connected),
            "desktopChannel": "kimi-kap", "cliChannel": "completion-hook",
        });
        listed
    }

    /// One message from the person into a session Agent HUD already sees,
    /// over the route they pinned for that session's card where they pinned
    /// one.
    pub(super) fn hud_send(&self, to: &str, text: &str) -> Result<MessageReceipt, String> {
        self.send_user_prompt(to, text, &new_id())
    }

    pub(crate) fn send_user_prompt(&self, to: &str, text: &str, attempt: &str) -> Result<MessageReceipt, String> {
        let sessions = self.delivery_sessions();
        let target = resolve_target(&sessions, to)?;
        let preferences = self.preferences();
        if !self.delivery_enabled(target, &preferences) { return Err("The user turned off messages to this client.".into()); }
        validate_text(text)?;
        let gate = self.gate(&target.id);
        let _turn = gate.lock().unwrap();
        let row = receipt(None, Some(target.id.clone()), target.agent, None, 0, "queue");
        let digest = fingerprint(&serde_json::to_vec(&(to, text.trim())).map_err(|error| error.to_string())?);
        let mut journal = self.0.journal.lock().unwrap();
        if let Some(existing) = journal.find_attempt(None, attempt, &digest)? { return Ok(existing); }
        let mut record = Record::open(row.clone(), attempt, digest, None);
        record.text_hash = fingerprint(text.trim().as_bytes());
        journal.reserve(record)?;
        drop(journal);
        let result = clients::send(&self.0.directory, target, &row.id, text, false, true, None, &preferences);
        let receipt = self.finish(row, result, None);
        self.emit_flight(flights::from_user(&receipt.client, &target.id, receipt.state == "failed"));
        Ok(receipt)
    }


    /// A session the person starts from the composer, in a folder they
    /// authorized or in an isolated task folder when they name none. One
    /// request id is one start: its receipt is saved as uncertain before the
    /// client is asked, so a retry returns that receipt instead of starting
    /// a second session.
    pub(super) fn hud_start(&self, request: &str, text: &str) -> Result<MessageReceipt, String> {
        let request: HudStart = serde_json::from_str(request).map_err(|_| "The new-session request could not be read.".to_owned())?;
        if request.kind != "new" { return Err("Choose a session or a new one.".into()); }
        validate_text(text)?;
        if !plain_id(&request.request_id) || request.request_id.len() > 120 { return Err("Invalid request id.".into()); }
        let preferences = self.preferences();
        let client = clients::START_CLIENTS.iter().copied().find(|client| clients::start_id(*client) == request.client)
            .ok_or("This client cannot start a local session.")?;
        if !preferences.allows(client_id(client)) { return Err("The user turned off messages to this client.".into()); }
        if client == AgentKind::Kimi && (!preferences.kimi_desktop_delivery || request.model.is_some()) {
            return Err("Kimi Code Desktop requires its experimental delivery setting and starts in its own model.".into());
        }
        if client == AgentKind::Antigravity && !preferences.antigravity_delivery {
            return Err("Antigravity CLI delivery requires its experimental delivery setting.".into());
        }
        if request.model.as_deref().is_some_and(|model| !valid_model(model))
            || request.reasoning_effort.as_deref().is_some_and(|effort| !valid_model(effort)) {
            return Err("Invalid model name.".into());
        }
        if request.permission.is_some() && clients::permission_levels(client).is_empty() {
            return Err("The channel that starts this client takes no permission level.".into());
        }
        let digest = fingerprint(&serde_json::to_vec(&json!([
            &request.client, &request.folder, &request.model, &request.reasoning_effort, &request.permission, text.trim()
        ])).map_err(|error| error.to_string())?);
        let mut journal = self.0.journal.lock().unwrap();
        if let Some(receipt) = journal.find_attempt(None, &request.request_id, &digest)? { return Ok(receipt); }
        let accepted = offered_folders(&preferences.start_folders, None);
        let mut row = receipt(None, None, client, None, 0, "start");
        let path = match request.folder.as_deref().filter(|folder| !folder.is_empty()) {
            None => {
                let path = self.0.directory.join("session-workspaces").join(&row.id);
                std::fs::create_dir_all(&path).map_err(|error| format!("Could not create the isolated workspace: {error}"))?;
                path
            }
            Some(folder) => super::directory_exists(Path::new(folder)).filter(|path| accepted.contains(path))
                .ok_or("Choose one of the offered folders, or use an empty folder for an isolated workspace.")?,
        };
        let mut record = Record::open(row.clone(), request.request_id.clone(), digest, None);
        record.chain = row.id.clone();
        record.text_hash = fingerprint(text.trim().as_bytes());
        journal.reserve(record)?;
        drop(journal);
        let result = clients::start(self, client, &row.id, &path, text, request.model.as_deref(), request.reasoning_effort.as_deref());
        if let Some(session) = &result.session { row.to = Some(session.clone()); }
        let receipt = self.finish(row, result, None);
        self.emit_flight(flights::from_user(&receipt.client, receipt.to.as_deref().unwrap_or_default(), receipt.state == "failed"));
        Ok(receipt)
    }

    /// The turn the person stops from the composer, named as they saw it, so
    /// a stop never ends a turn that began since. Only a client with a
    /// verified Windows stop route is asked; the rest say so.
    pub(crate) fn hud_stop(&self, session: &str, turn: Option<&str>, request_id: &str) -> Result<MessageReceipt, String> {
        if !plain_id(request_id) || request_id.len() > 120 { return Err("Invalid request id.".into()); }
        let turn = turn.filter(|turn| !turn.is_empty() && turn.len() <= 256).ok_or("Select a turn that is still running.")?;
        let digest = fingerprint(&serde_json::to_vec(&json!([session, turn])).map_err(|error| error.to_string())?);
        if let Some(receipt) = self.0.journal.lock().unwrap().find_attempt(None, request_id, &digest)? {
            return Ok(receipt);
        }
        let sessions = self.delivery_sessions();
        let target = resolve_target(&sessions, session)?;
        if !clients::stoppable_turn(target.agent) {
            return Err("Agent HUD has no verified Windows route to stop a turn of this client.".into());
        }
        let row = receipt(None, Some(target.id.clone()), target.agent, None, 0, "stop");
        let gate = self.gate(&target.id);
        let _held = gate.lock().unwrap();
        let mut journal = self.0.journal.lock().unwrap();
        if let Some(receipt) = journal.find_attempt(None, request_id, &digest)? { return Ok(receipt); }
        journal.reserve(Record::open(row.clone(), request_id.to_owned(), digest, None))?;
        drop(journal);
        let result = clients::stop_turn(&self.0.directory, target, &row.id, Some(turn));
        Ok(self.finish(row, result, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sender() -> SessionView {
        SessionView::new_base(
            "sender".into(), AgentKind::Codex, "Sender".into(), None, None,
            SessionStatus::Running, String::new(), SessionSource::Hook,
            chrono::Utc::now().timestamp_millis(),
        )
    }

    #[test]
    fn an_unreadable_transcript_still_stops_at_the_limit_and_a_new_turn_resets() {
        let sender = sender();
        let limit = Some(4);
        let mut record = Record::open(receipt(Some("prior".into()), Some(sender.id.clone()), sender.agent, None, 3, "queue"), "attempt", "fingerprint", None);
        record.destination_turn = Some("current".into());
        assert_eq!(chain_depth(&[record.clone()], &sender, Some("current"), limit, None).unwrap().0, 4);
        record.receipt.depth = 4;
        assert!(chain_depth(&[record.clone()], &sender, Some("current"), limit, None).is_err());
        assert_eq!(chain_depth(&[record.clone()], &sender, Some("next"), limit, None).unwrap().0, 1);
    }

    #[test]
    fn a_prompt_that_is_not_a_received_message_starts_again_at_one() {
        let sender = sender();
        let mut record = Record::open(receipt(Some("prior".into()), Some(sender.id.clone()), sender.agent, None, 4, "queue"), "attempt", "fingerprint", None);
        record.text_hash = fingerprint(b"the handoff");
        record.destination_turn = Some("current".into());
        assert!(continuing(&[record.clone()], &sender, Some("the handoff"), Some("current")).is_some());
        assert!(continuing(&[record.clone()], &sender, Some(&format!("please look at {}", record.receipt.id)), None).is_some());
        assert!(continuing(&[record], &sender, Some("a brand new question from the user"), Some("current")).is_none());
        assert_eq!(chain_depth(&[], &sender, None, Some(10), None).unwrap().0, 1);
    }

    #[test]
    fn an_unreadable_idle_reply_keeps_the_message_it_answers() {
        let mut sender = sender();
        sender.status = SessionStatus::Idle;
        let mut answered = Record::open(receipt(Some("prior".into()), Some(sender.id.clone()), sender.agent, None, 4, "queue"), "attempt", "fingerprint", None);
        answered.receipt.at_ms = 0;
        answered.destination_turn = Some("old".into());
        assert_eq!(chain_depth(&[answered.clone()], &sender, None, Some(10), Some(&answered)).unwrap().0, 5);
    }

    #[test]
    fn steer_on_its_own_still_labels_a_message_the_user_wanted_sent_as_them() {
        let mut preferences = super::super::preferences::Preferences { as_user: true, ..Default::default() };
        assert_eq!(shape(&preferences, false, false, false), (true, false));
        assert_eq!(shape(&preferences, true, false, false), (false, false));
        preferences.replies = super::super::preferences::Replies::WhenNeeded;
        assert_eq!(shape(&preferences, false, true, false), (false, true));
    }

    fn host(temp: &crate::test_support::TempDir) -> McpHost {
        let manager = hud_core::HudStateManager::new(Some(temp.path().join("config.json")), None, "agent-hud-chain-test");
        let host = McpHost::new(manager, temp.path().to_path_buf(), |_| {});
        let mut preferences = host.preferences();
        preferences.kimi_desktop_delivery = true;
        host.update_preferences(preferences).unwrap();
        host
    }

    fn attempts(host: &McpHost, attempt: &str) -> usize {
        host.0.journal.lock().unwrap().records.iter().filter(|row| row.attempt == attempt).count()
    }

    #[test]
    fn a_pending_claude_start_keeps_its_receipt_through_confirmation() {
        let temp = crate::test_support::TempDir::new().unwrap();
        let host = host(&temp);
        let first = receipt(None, None, AgentKind::ClaudeCode, None, 0, "start");
        host.0.journal.lock().unwrap().reserve(Record::open(first.clone(), "start-1", "payload", None)).unwrap();
        let waiting = host.finish(first, clients::Outcome::success("awaiting_trust").in_session("claude-session".into()), None);
        let opened = host.finish(waiting, clients::Outcome::success("launched"), None);
        assert!(opened.result()["delivered"].is_null());
        assert_eq!(opened.to.as_deref(), Some("claude-session"));
        let confirmed = host.finish(opened.clone(), clients::Outcome::success("started"), None);
        assert_eq!(confirmed.result()["delivered"], true);
        let retried = host.0.journal.lock().unwrap().find_attempt(None, "start-1", "payload").unwrap().unwrap();
        assert_eq!(retried.id, opened.id);
        assert_eq!(retried.state, "started");
    }

    /// One request id is one start. The receipt is saved before the client
    /// is asked, so a retry returns that receipt instead of asking again and
    /// starting a second session; a different request under the same id is
    /// refused.
    #[test]
    fn a_repeated_start_request_returns_its_own_receipt() {
        let temp = crate::test_support::TempDir::new().unwrap();
        let host = host(&temp);
        let request = json!({"kind":"new","client":"kimi-desktop","requestId":"req-1"}).to_string();
        let first = host.hud_start(&request, "hello").unwrap();
        assert_eq!(first.operation, "start");
        assert_eq!(attempts(&host, "req-1"), 1);
        let again = host.hud_start(&request, "hello").unwrap();
        assert_eq!(again.id, first.id, "the retry returns the receipt the first attempt saved");
        assert_eq!(again.state, first.state);
        assert_eq!(attempts(&host, "req-1"), 1, "no second session was started");
        assert!(host.hud_start(&request, "a different request").is_err(), "one id is one request");
        assert_eq!(attempts(&host, "req-1"), 1);
    }

    /// Only an authorized folder, or none for an isolated task folder, is
    /// started in; a request that cannot be read is refused before anything
    /// is asked of the client.
    #[test]
    fn a_start_names_an_authorized_folder_or_none() {
        let temp = crate::test_support::TempDir::new().unwrap();
        let host = host(&temp);
        let refused = json!({"kind":"new","client":"codex","folder":"C:\\not-offered","requestId":"req-2"}).to_string();
        assert!(host.hud_start(&refused, "hello").is_err());
        assert_eq!(attempts(&host, "req-2"), 0, "nothing was reserved for a refused folder");
        let unknown = json!({"kind":"new","client":"cursor","requestId":"req-3"}).to_string();
        assert!(host.hud_start(&unknown, "hello").is_err());
        let bad = json!({"kind":"new","client":"codex","requestId":"req:4"}).to_string();
        assert!(host.hud_start(&bad, "hello").is_err(), "an id with a colon is not a request id");
        let other = json!({"kind":"session","client":"codex","requestId":"req-5"}).to_string();
        assert!(host.hud_start(&other, "hello").is_err());
        // Kimi Code Desktop starts in its own model: naming one is refused.
        let model = json!({"kind":"new","client":"kimi-desktop","model":"deepseek/chat","requestId":"req-6"}).to_string();
        assert!(host.hud_start(&model, "hello").is_err());
        // No Windows channel takes a permission level at a start yet.
        let level = json!({"kind":"new","client":"codex","permission":"full-access","requestId":"req-7"}).to_string();
        assert!(host.hud_start(&level, "hello").is_err());
        assert_eq!(attempts(&host, "req-7"), 0);
    }

    /// A stop is only asked of a client with a verified Windows route, and
    /// the composer's target string tells a new session from a session id.
    #[test]
    fn a_stop_is_asked_only_where_a_route_was_verified() {
        let temp = crate::test_support::TempDir::new().unwrap();
        let host = host(&temp);
        assert!(host.hud_stop("codex:fixture", None, "stop-1").is_err());
        assert!(host.user_send("{\"kind\":\"new\"}", "").is_err(), "an empty message is refused");
        let listed = host.user_sessions();
        assert!(listed["kimiCode"]["desktopChannel"] == "kimi-kap");
        assert!(listed["kimiCode"]["cliChannel"] == "completion-hook");
        for row in listed["sessions"].as_array().into_iter().flatten() {
            assert!(row.get("stop").is_none(), "no stop control without a verified route");
        }
    }
}
