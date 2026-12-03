use super::{clients, commit::Commit, directory_exists, journal::fingerprint, prompt::{self, Composed, Language}, sender::{client_id, same_id}, transcript, MessageReceipt};
use super::journal::Record;
use hud_core::{AgentKind, SessionSource, SessionStatus, SessionView};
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

pub(super) fn offered_folders(sessions: &[SessionView], client: AgentKind, sender: Option<&SessionView>) -> Vec<PathBuf> {
    let mut offered = Vec::new();
    for cwd in sender.into_iter().chain(sessions.iter().filter(|session| session.agent == client && session.parent_session_id.is_none() && session.source != SessionSource::Simulated))
        .filter_map(|session| session.cwd.as_deref()).filter_map(|cwd| directory_exists(Path::new(cwd))) {
        if !offered.contains(&cwd) { offered.push(cwd); }
        if offered.len() == 10 { break; }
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
}
