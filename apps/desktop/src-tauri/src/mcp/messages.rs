use super::{clients, directory_exists, journal::{fingerprint, Record}, sender::{client_id, parse_client, plain_id, same_id}, CallContext, McpHost, MessageReceipt, CHAIN_LIMIT};
use hud_core::{AgentKind, SessionSource, SessionStatus, SessionView};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::{Path, PathBuf}, sync::{Arc, Mutex, Weak}};
use uuid::Uuid;

const HANDOFF_WINDOW_MS: i64 = 2 * 60 * 60 * 1000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendArguments {
    to: Option<String>,
    text: String,
    delivery: Option<Delivery>,
    reply_to: Option<String>,
    #[serde(default)]
    require_reply: bool,
    request_id: Option<String>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Delivery { Queue, Steer }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartArguments {
    client: String,
    text: String,
    folder: Option<String>,
    model: Option<String>,
    #[serde(default)]
    require_reply: bool,
    request_id: Option<String>,
}

impl McpHost {
    pub fn user_sessions(&self) -> Value {
        let sessions = self.delivery_sessions();
        self.list(&sessions, None)
    }

    pub fn user_messages(&self) -> Vec<MessageReceipt> {
        self.0.journal.lock().unwrap().recent(None, None, 50)
    }

    pub fn user_send(&self, to: &str, text: &str) -> Result<MessageReceipt, String> {
        let sessions = self.delivery_sessions();
        let target = resolve_target(&sessions, to)?;
        validate_text(text)?;
        let attempt = new_id();
        let gate = self.gate(&target.id);
        let _turn = gate.lock().unwrap();
        let row = receipt(None, Some(target.id.clone()), target.agent, None, 0, "queue");
        self.0.journal.lock().unwrap().reserve(Record {
            receipt: row.clone(), attempt, fingerprint: fingerprint(text.as_bytes()),
            sender_turn: None, destination_turn: None,
        })?;
        let result = clients::send(&self.0.directory, target, &row.id, text, false, true);
        Ok(self.finish(row, result))
    }

    pub(super) fn call_messaging(&self, name: &str, args: Value, context: &CallContext, attempt: &str) -> Result<Value, String> {
        let sessions = self.delivery_sessions();
        let sender = || {
            if let Some((agent, id)) = clients::addons::caller(&self.0.directory, context, name, &args) {
                return sessions.iter().find(|session| session.agent == agent && same_id(session, &id))
                    .ok_or_else(|| "The add-on's session is no longer available in Agent HUD.".to_owned());
            }
            context.identify(&sessions)
        };
        match name {
            "list_sessions" => Ok(self.list(&sessions, sender().ok())),
            "list_models" => {
                let client = args["client"].as_str().map(|client| parse_client(client)
                    .filter(|client| clients::START_CLIENTS.contains(client)).ok_or("Unsupported model catalog client."))
                    .transpose()?;
                Ok(json!({"clients":clients::START_CLIENTS.iter().filter(|agent| client.is_none_or(|client| client == **agent))
                    .map(|agent| clients::models(&self.0.directory, *agent, &sessions)).collect::<Vec<_>>()}))
            }
            "list_sent_messages" => {
                let from = sender()?;
                let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 50) as usize;
                Ok(json!({"messages":self.0.journal.lock().unwrap().recent(Some(&from.id), args["since"].as_i64(), limit)}))
            }
            "send_message" | "start_session" => {
                let sender = sender()?;
                if sender.parent_session_id.is_some() { return Err("A child session reports to its own parent.".into()); }
                let payload = fingerprint(&serde_json::to_vec(&json!([name, &args])).map_err(|error| error.to_string())?);
                let attempt = args["request_id"].as_str().unwrap_or(attempt).to_owned();
                if !plain_id(&attempt) || attempt.len() > 128 { return Err("Invalid request id.".into()); }
                let sender_turn = context.codex_turn.as_deref().filter(|_| sender.agent == AgentKind::Codex);
                let result = if name == "send_message" {
                    let args = serde_json::from_value::<SendArguments>(args).map_err(|error| error.to_string())?;
                    self.agent_send(&sessions, sender, sender_turn, &attempt, payload, args)?
                } else {
                    let args = serde_json::from_value::<StartArguments>(args).map_err(|error| error.to_string())?;
                    self.agent_start(&sessions, sender, sender_turn, &attempt, payload, args)?
                };
                Ok(result.result())
            }
            _ => Err("Unknown messaging tool.".into()),
        }
    }

    fn delivery_sessions(&self) -> Vec<SessionView> {
        let mut sessions = self.0.manager.snapshot().sessions;
        for observed in clients::addons::observed(&self.0.directory) {
            let existing = sessions.iter_mut().find(|session| {
                session.agent == observed.agent && same_id(session, &observed.id)
            });
            if let Some(session) = existing {
                session.pid = observed.pid.or(session.pid);
                if session.pending_approval_count == 0 && session.updated_at_ms <= observed.at {
                    session.status = observed.status;
                    session.updated_at_ms = observed.at;
                }
                continue;
            }
            sessions.push(SessionView::new_base(
                observed.id, observed.agent, observed.name.unwrap_or_else(|| observed.agent.label().to_owned()),
                observed.cwd, observed.pid, observed.status, String::new(), SessionSource::Hook, observed.at,
            ));
        }
        sessions.sort_by_key(|session| std::cmp::Reverse(session.updated_at_ms));
        sessions
    }

    fn agent_send(&self, sessions: &[SessionView], sender: &SessionView, sender_turn: Option<&str>, attempt: &str, fingerprint: String, args: SendArguments) -> Result<MessageReceipt, String> {
        validate_text(&args.text)?;
        let _ = &args.request_id;
        let steer = args.delivery == Some(Delivery::Steer);
        let mut journal = self.0.journal.lock().unwrap();
        if let Some(receipt) = journal.find_attempt(Some(&sender.id), attempt, &fingerprint)? { return Ok(receipt); }
        let reply = args.reply_to.as_ref().map(|id| {
            if steer { return Err("Replies must use queued delivery."); }
            journal.records.iter().find(|row| row.receipt.id == *id && row.receipt.to.as_deref() == Some(&sender.id) && row.receipt.state != "failed")
                .ok_or("This session did not receive that message.")
        }).transpose()?;
        let reply_sender = reply.and_then(|row| row.receipt.from.as_deref());
        let to = args.to.as_deref().or(reply_sender).ok_or("Choose a target session from list_sessions.")?;
        let target = resolve_target(sessions, to)?;
        if target.id == sender.id { return Err("Choose a different session.".into()); }
        if reply_sender.is_some_and(|original| target.id != original) {
            return Err("A reply must go to the original sender.".into());
        }
        if steer && (!matches!(target.agent, AgentKind::Codex | AgentKind::DeepSeek)
            || target.status != SessionStatus::Running || target.pending_approval_count != 0)
        {
            return Err("Steering requires a running Codex or DeepSeek Harness turn with no pending input.".into());
        }
        let depth = chain_depth(&journal.records, sender, sender_turn, reply)?;
        let row = receipt(Some(sender.id.clone()), Some(target.id.clone()), target.agent, args.reply_to, depth, if steer {"steer"} else {"queue"});
        journal.reserve(Record { receipt: row.clone(), attempt: attempt.into(), fingerprint,
            sender_turn: sender_turn.map(str::to_owned), destination_turn: None })?;
        drop(journal);
        let text = labelled_prompt(sender, &row, &args.text, args.require_reply);
        let gate = self.gate(&target.id);
        let _turn = gate.lock().unwrap();
        let result = clients::send(&self.0.directory, target, &row.id, &text, steer, false);
        Ok(self.finish(row, result))
    }

    fn agent_start(&self, sessions: &[SessionView], sender: &SessionView, sender_turn: Option<&str>, attempt: &str, fingerprint: String, args: StartArguments) -> Result<MessageReceipt, String> {
        validate_text(&args.text)?;
        let _ = &args.request_id;
        let client = parse_client(&args.client).filter(|client| clients::START_CLIENTS.contains(client))
            .ok_or("This client cannot start a local session.")?;
        let mut journal = self.0.journal.lock().unwrap();
        if let Some(receipt) = journal.find_attempt(Some(&sender.id), attempt, &fingerprint)? { return Ok(receipt); }
        let depth = chain_depth(&journal.records, sender, sender_turn, None)?;
        let accepted = offered_folders(sessions, client, Some(sender));
        let folder = args.folder.as_deref().or(sender.cwd.as_deref()).unwrap_or("");
        let row = receipt(Some(sender.id.clone()), None, client, None, depth, "start");
        let path = if folder.is_empty() {
            let root = self.0.directory.join("session-workspaces");
            let path = root.join(&row.id);
            std::fs::create_dir_all(&path).map_err(|error| format!("Could not create the isolated workspace: {error}"))?;
            path
        } else {
            directory_exists(Path::new(folder)).filter(|p| accepted.contains(p))
                .ok_or("Choose one of the offered folders, or use an empty folder for an isolated workspace.")?
        };
        if args.model.as_deref().is_some_and(|model| !valid_model(model)) { return Err("Invalid model name.".into()); }
        journal.reserve(Record { receipt: row.clone(), attempt: attempt.into(), fingerprint,
            sender_turn: sender_turn.map(str::to_owned), destination_turn: None })?;
        drop(journal);
        let text = labelled_prompt(sender, &row, &args.text, args.require_reply);
        let result = clients::start(&self.0.directory, client, &row.id, &path, &text, args.model.as_deref());
        Ok(self.finish(row, result))
    }

    fn finish(&self, mut row: MessageReceipt, outcome: clients::Outcome) -> MessageReceipt {
        row.state = outcome.state.to_owned();
        row.reason = outcome.reason;
        if outcome.session.is_some() { row.to = outcome.session; }
        let row = self.0.journal.lock().unwrap().finish(row, outcome.turn);
        (self.0.emit)(row.clone());
        row
    }

    pub(super) fn reconcile_queues(&self) {
        let queued: Vec<_> = self.0.journal.lock().unwrap().records.iter()
            .filter(|row| row.receipt.state == "queued")
            .map(|row| row.receipt.clone()).collect();
        for row in queued {
            let Some(session) = &row.to else { continue; };
            let result = if row.client == "claude" {
                clients::claude::queue_result(&self.0.directory, session, &row.id)
            } else {
                parse_client(&row.client)
                    .and_then(|client| {
                        if clients::addons::CLIENTS.contains(&client) {
                            clients::addons::queue_result(&self.0.directory, client, session, &row.id)
                        } else {
                            super::stop_mailbox::queue_result(&self.0.directory, client, session, &row.id)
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
    }

    pub(super) fn gate(&self, id: &str) -> Arc<Mutex<()>> {
        let mut gates = self.0.gates.lock().unwrap();
        gates.retain(|_, gate| gate.strong_count() != 0);
        if let Some(gate) = gates.get(id).and_then(Weak::upgrade) { return gate; }
        let gate = Arc::new(Mutex::new(()));
        gates.insert(id.into(), Arc::downgrade(&gate));
        gate
    }

    fn list(&self, sessions: &[SessionView], sender: Option<&SessionView>) -> Value {
        let codex_steer = sessions.iter().any(|s| s.agent == AgentKind::Codex && s.status == SessionStatus::Running) && clients::codex::owner_available();
        let rows: Vec<_> = sessions.iter().filter(|s| s.parent_session_id.is_none() && s.source != SessionSource::Simulated)
            .take(100).map(|s| {
                let (reachable, reason) = clients::reachability(&self.0.directory, s);
                json!({"id":s.id,"client":client_id(s.agent),"title":s.title,"cwd":s.cwd,"status":s.status,
                    "reachable":reachable,"reason":reason,"steerable":s.status == SessionStatus::Running && s.pending_approval_count == 0 &&
                        ((s.agent == AgentKind::Codex && codex_steer) || (s.agent == AgentKind::DeepSeek && reachable == Some(true))),
                    "me":sender.is_some_and(|from| from.id == s.id)})
            }).collect();
        let start_folders: serde_json::Map<String, Value> = clients::START_CLIENTS.iter().filter(|client| clients::can_start(&self.0.directory, **client))
            .map(|client| (client_id(*client).to_owned(), json!(offered_folders(sessions, *client, sender)))).collect();
        json!({"sessions":rows,"startFolders":start_folders,"chainLimit":CHAIN_LIMIT})
    }
}

fn receipt(from: Option<String>, to: Option<String>, client: AgentKind, reply_to: Option<String>, depth: u8, operation: &str) -> MessageReceipt {
    MessageReceipt { id: new_id(), from, to, client: client_id(client).to_owned(), state: "uncertain".to_owned(),
        at_ms: chrono::Utc::now().timestamp_millis(), reason: Some("The client has not confirmed acceptance.".to_owned()),
        reply_to, depth, operation: operation.to_owned() }
}

fn chain_depth(records: &[Record], sender: &SessionView, turn: Option<&str>, reply: Option<&Record>) -> Result<u8, String> {
    let cutoff = chrono::Utc::now().timestamp_millis() - HANDOFF_WINDOW_MS;
    let inbound = records.iter().rev().find(|row| {
        row.receipt.to.as_deref() == Some(&sender.id) && row.receipt.at_ms >= cutoff && row.receipt.state != "failed" &&
        match (&row.destination_turn, turn) {
            (Some(destination), Some(turn)) => destination == turn,
            _ => matches!(sender.status, SessionStatus::Running | SessionStatus::WaitingInput | SessionStatus::WaitingApproval)
                && row.receipt.at_ms <= sender.updated_at_ms.saturating_add(30_000),
        }
    });
    let depth = reply.into_iter().chain(inbound).map(|row| row.receipt.depth).max().unwrap_or(0).saturating_add(1);
    if depth > CHAIN_LIMIT { return Err(format!("The agent delivery chain reached {CHAIN_LIMIT} passes. Start a new handoff after user input.")); }
    Ok(depth)
}

fn resolve_target<'a>(sessions: &'a [SessionView], to: &str) -> Result<&'a SessionView, String> {
    let mut matches = sessions.iter().filter(|session| session.source != SessionSource::Simulated &&
        session.parent_session_id.is_none() && same_id(session, to));
    match (matches.next(), matches.next()) {
        (Some(target), None) => Ok(target),
        (Some(_), Some(_)) => Err("That session id is ambiguous. Select a complete id from list_sessions.".into()),
        _ => Err("The recipient session is no longer available in Agent HUD.".into()),
    }
}

fn offered_folders(sessions: &[SessionView], client: AgentKind, sender: Option<&SessionView>) -> Vec<PathBuf> {
    let mut offered = Vec::new();
    for cwd in sender.into_iter().chain(sessions.iter().filter(|s| s.agent == client && s.parent_session_id.is_none() && s.source != SessionSource::Simulated))
        .filter_map(|session| session.cwd.as_deref()).filter_map(|cwd| directory_exists(Path::new(cwd))) {
        if !offered.contains(&cwd) { offered.push(cwd); }
        if offered.len() == 10 { break; }
    }
    offered
}

fn validate_text(text: &str) -> Result<(), String> {
    if text.trim().is_empty() || text.chars().count() > 40_000 || text.contains('\0') {
        return Err("Enter a message of 1 to 40,000 characters.".into());
    }
    if text.trim_start().starts_with('/') { return Err("Client slash commands are unavailable through Agent HUD messaging.".into()); }
    if text.trim_start().starts_with("[Agent HUD") { return Err("Message text may not impersonate an Agent HUD source label.".into()); }
    Ok(())
}

fn valid_model(model: &str) -> bool {
    (1..=160).contains(&model.len()) && !model.starts_with('-') &&
        model.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b':' | b'.' | b'-' | b'_'))
}

fn labelled_prompt(sender: &SessionView, receipt: &MessageReceipt, text: &str, require_reply: bool) -> String {
    let line = format!("[Agent HUD · from {} · {} · sender {}]\n\n{text}", client_id(sender.agent), receipt.id, sender.id);
    if require_reply { format!("{line}\n\nReply using Agent HUD send_message with reply_to: {}.", receipt.id) } else { line }
}

fn new_id() -> String { format!("m-{}", Uuid::new_v4().simple()) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_chain_stops_at_limit_and_does_not_inherit_an_unrelated_turn() {
        let sender = SessionView::new_base(
            "sender".into(), AgentKind::Codex, "Sender".into(), None, None,
            SessionStatus::Running, String::new(), SessionSource::Hook,
            chrono::Utc::now().timestamp_millis(),
        );
        let mut record = Record {
            receipt: receipt(Some("prior".into()), Some(sender.id.clone()), sender.agent, None, CHAIN_LIMIT - 1, "queue"),
            attempt: "attempt".into(),
            fingerprint: "fingerprint".into(),
            sender_turn: None,
            destination_turn: Some("current".into()),
        };
        assert_eq!(chain_depth(&[record.clone()], &sender, Some("current"), None), Ok(CHAIN_LIMIT));
        record.receipt.depth = CHAIN_LIMIT;
        assert!(chain_depth(&[record.clone()], &sender, Some("current"), None).is_err());
        assert_eq!(chain_depth(&[record.clone()], &sender, Some("next"), None), Ok(1));
        assert!(chain_depth(&[], &sender, Some("next"), Some(&record)).is_err());
    }
}
