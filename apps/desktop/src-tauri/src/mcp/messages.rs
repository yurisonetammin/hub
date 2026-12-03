use super::{clients, commit::Commit, flights, journal::Record, sender::{client_id, parse_client, plain_id, same_id}, CallContext, McpHost, MessageReceipt};
use hud_core::{AgentKind, SessionSource, SessionView};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::Path, sync::{Arc, Mutex, Weak}};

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
    model: Option<String>,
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
    #[serde(rename = "reasoningEffort")]
    reasoning_effort: Option<String>,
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
        let target = super::chain::resolve_target(&sessions, to)?;
        super::chain::validate_text(text)?;
        let attempt = super::chain::new_id();
        let gate = self.gate(&target.id);
        let _turn = gate.lock().unwrap();
        let row = super::chain::receipt(None, Some(target.id.clone()), target.agent, None, 0, "queue");
        self.0.journal.lock().unwrap().reserve(Record::open(row.clone(), attempt, super::journal::fingerprint(text.as_bytes()), None))?;
        let result = clients::send(&self.0.directory, target, &row.id, text, false, true, None);
        Ok(self.finish(row, result, None))
    }

    pub(super) fn call_messaging(&self, name: &str, args: Value, context: &CallContext, attempt: &str, call: Option<&str>) -> Result<Value, String> {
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
                let revision = super::chain::commit_of(sender);
                let payload = super::journal::fingerprint(&serde_json::to_vec(&json!([name, &args])).map_err(|error| error.to_string())?);
                let attempt = args["request_id"].as_str().unwrap_or(attempt).to_owned();
                if !plain_id(&attempt) || attempt.len() > 120 { return Err("Invalid request id.".into()); }
                let sender_turn = context.codex_turn.as_deref().filter(|_| sender.agent == AgentKind::Codex);
                let result = if name == "send_message" {
                    let args = serde_json::from_value::<SendArguments>(args).map_err(|error| error.to_string())?;
                    self.agent_send(&sessions, sender, sender_turn, &attempt, payload, call, revision.as_ref(), args)?
                } else {
                    let args = serde_json::from_value::<StartArguments>(args).map_err(|error| error.to_string())?;
                    self.agent_start(&sessions, sender, sender_turn, &attempt, payload, call, revision.as_ref(), args)?
                };
                Ok(result.result())
            }
            _ => Err("Unknown messaging tool.".into()),
        }
    }

    pub(super) fn delivery_sessions(&self) -> Vec<SessionView> {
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

    fn agent_send(&self, sessions: &[SessionView], sender: &SessionView, sender_turn: Option<&str>, attempt: &str, fingerprint: String, call: Option<&str>, revision: Option<&Commit>, args: SendArguments) -> Result<MessageReceipt, String> {
        super::chain::validate_text(&args.text)?;
        let _ = &args.request_id;
        let preferences = self.preferences();
        let steer = args.delivery == Some(Delivery::Steer);
        let mut journal = self.0.journal.lock().unwrap();
        if let Some(receipt) = journal.find_attempt(Some(&sender.id), attempt, &fingerprint)? { return Ok(receipt); }
        let queued_attempt = format!("{attempt}-queued");
        if let Some(receipt) = journal.find_attempt(Some(&sender.id), &queued_attempt, &fingerprint)? { return Ok(receipt); }
        let reply = args.reply_to.as_ref().map(|id| {
            if steer { return Err("Replies must use queued delivery.".into()); }
            journal.records.iter().find(|row| row.receipt.id == *id && row.receipt.to.as_deref() == Some(&sender.id) && row.receipt.state != "failed")
                .cloned().ok_or_else(|| "This session did not receive that message.".to_owned())
        }).transpose()?;
        let reply_sender = reply.as_ref().and_then(|row| row.receipt.from.clone());
        let to = args.to.clone().or(reply_sender.clone()).ok_or("Choose a target session from list_sessions.")?;
        let target = super::chain::resolve_target(sessions, &to)?.clone();
        if target.id == sender.id { return Err("Choose a different session.".into()); }
        if reply_sender.as_ref().is_some_and(|original| target.id != *original) {
            return Err("A reply must go to the original sender.".into());
        }
        if !preferences.allows(client_id(target.agent)) {
            drop(journal);
            self.emit_between(sender, &target, false, true);
            return Err("The user turned off messages to this client.".into());
        }
        if steer && !super::chain::can_steer(&target) {
            drop(journal);
            self.emit_between(sender, &target, false, true);
            return Err("Steering requires a running Codex or DeepSeek Harness turn with no pending input.".into());
        }
        if let Some(model) = args.model.as_deref() {
            if !super::chain::valid_model(model) { return Err("Invalid model name.".into()); }
            if target.agent != AgentKind::DeepSeek || !clients::addons::offers_model(&self.0.directory, model) {
                drop(journal);
                self.emit_between(sender, &target, false, true);
                return Err("Only a DeepSeek Harness model from list_models can be set on send_message.".into());
            }
        }
        let (depth, chain_id) = match super::chain::chain_depth(&journal.records, sender, sender_turn, preferences.limit, reply.as_ref()) {
            Ok(value) => value,
            Err(error) => {
                drop(journal);
                self.emit_between(sender, &target, false, true);
                return Err(error);
            }
        };
        let auto_steer = !steer && reply.as_ref().is_some_and(|row| super::chain::same_turn(&target, row));
        let operation = if steer || auto_steer { "steer" } else { "queue" };
        let (plain, ask) = super::chain::shape(&preferences, steer || auto_steer, args.require_reply, reply.is_some());
        let mut row = super::chain::receipt(Some(sender.id.clone()), Some(target.id.clone()), target.agent, args.reply_to.clone(), depth, operation);
        let mut record = Record::open(row.clone(), attempt, fingerprint.clone(), sender_turn.map(str::to_owned));
        record.chain = if chain_id.is_empty() { row.id.clone() } else { chain_id.clone() };
        record.asked = ask;
        record.call_id = call.map(str::to_owned);
        let text = super::chain::render(self.language(), sender, client_id(target.agent), &row, &args.text, ask, steer || auto_steer, preferences.steer_on_own, revision, plain);
        record.text_hash = super::journal::fingerprint(text.trim().as_bytes());
        journal.reserve(record)?;
        drop(journal);
        let gate = self.gate(&target.id);
        let _held = gate.lock().unwrap();
        let mut result = clients::send(&self.0.directory, &target, &row.id, &text, steer || auto_steer, plain, args.model.as_deref());
        if auto_steer && result.state == "failed" {
            let mut failed = row.clone();
            failed.state = "failed".into();
            failed.reason = result.reason.clone();
            {
                let mut journal = self.0.journal.lock().unwrap();
                journal.finish(failed, None);
                journal.patch(&row.id, |r| r.call_id = None);
            }
            let (plain, ask) = super::chain::shape(&preferences, false, args.require_reply, true);
            let mut queued = super::chain::receipt(Some(sender.id.clone()), Some(target.id.clone()), target.agent, args.reply_to.clone(), depth, "queue");
            queued.id = format!("{}-queued", row.id);
            let text = super::chain::render(self.language(), sender, client_id(target.agent), &queued, &args.text, ask, false, false, revision, plain);
            let mut record = Record::open(queued.clone(), queued_attempt, fingerprint, sender_turn.map(str::to_owned));
            record.chain = chain_id;
            record.asked = ask;
            record.call_id = call.map(str::to_owned);
            record.text_hash = super::journal::fingerprint(text.trim().as_bytes());
            self.0.journal.lock().unwrap().reserve(record)?;
            result = clients::send(&self.0.directory, &target, &queued.id, &text, false, plain, args.model.as_deref());
            row = queued;
        }
        let finished = self.finish(row, result, Some(sender));
        if finished.state != "failed" {
            if let Some(parent) = finished.reply_to.clone() {
                self.0.journal.lock().unwrap().note_reply(&parent, &finished.id);
            }
        }
        Ok(finished)
    }

    fn agent_start(&self, sessions: &[SessionView], sender: &SessionView, sender_turn: Option<&str>, attempt: &str, fingerprint: String, call: Option<&str>, revision: Option<&Commit>, args: StartArguments) -> Result<MessageReceipt, String> {
        super::chain::validate_text(&args.text)?;
        let _ = &args.request_id;
        let preferences = self.preferences();
        let client = parse_client(&args.client).filter(|client| clients::START_CLIENTS.contains(client))
            .ok_or("This client cannot start a local session.")?;
        if !preferences.allows(client_id(client)) {
            return Err("The user turned off messages to this client.".into());
        }
        if args.reasoning_effort.is_some() && !matches!(client, AgentKind::Codex | AgentKind::DeepSeek) {
            return Err("This client does not take a reasoning effort when a session starts.".into());
        }
        if args.model.as_deref().is_some_and(|model| !super::chain::valid_model(model)) || args.reasoning_effort.as_deref().is_some_and(|effort| !super::chain::valid_model(effort)) {
            return Err("Invalid model name.".into());
        }
        let mut journal = self.0.journal.lock().unwrap();
        if let Some(receipt) = journal.find_attempt(Some(&sender.id), attempt, &fingerprint)? { return Ok(receipt); }
        let (depth, chain_id) = match super::chain::chain_depth(&journal.records, sender, sender_turn, preferences.limit, None) {
            Ok(value) => value,
            Err(error) => {
                drop(journal);
                self.emit_flight(flights::between(sender, client_id(client), "", true, false, true));
                return Err(error);
            }
        };
        let accepted = super::chain::offered_folders(sessions, client, Some(sender));
        let folder = args.folder.as_deref().or(sender.cwd.as_deref()).unwrap_or("");
        let (plain, ask) = super::chain::shape(&preferences, false, args.require_reply, false);
        let mut row = super::chain::receipt(Some(sender.id.clone()), None, client, None, depth, "start");
        let path = if folder.is_empty() {
            let root = self.0.directory.join("session-workspaces");
            let path = root.join(&row.id);
            std::fs::create_dir_all(&path).map_err(|error| format!("Could not create the isolated workspace: {error}"))?;
            path
        } else {
            super::directory_exists(Path::new(folder)).filter(|path| accepted.iter().any(|offered| offered == path))
                .ok_or("Choose one of the offered folders, or use an empty folder for an isolated workspace.")?
        };
        let mut record = Record::open(row.clone(), attempt, fingerprint, sender_turn.map(str::to_owned));
        record.chain = if chain_id.is_empty() { row.id.clone() } else { chain_id };
        record.asked = ask;
        record.call_id = call.map(str::to_owned);
        let text = super::chain::render(self.language(), sender, client_id(client), &row, &args.text, ask, false, false, revision, plain);
        record.text_hash = super::journal::fingerprint(text.trim().as_bytes());
        journal.reserve(record)?;
        drop(journal);
        let result = clients::start(&self.0.directory, client, &row.id, &path, &text, args.model.as_deref(), args.reasoning_effort.as_deref());
        if let Some(session) = &result.session { row.to = Some(session.clone()); }
        Ok(self.finish(row, result, Some(sender)))
    }

    pub(super) fn finish(&self, mut row: MessageReceipt, outcome: clients::Outcome, sender: Option<&SessionView>) -> MessageReceipt {
        row.state = outcome.state.to_owned();
        row.reason = outcome.reason;
        if outcome.session.is_some() { row.to = outcome.session; }
        let turn = outcome.turn.clone();
        let row = self.0.journal.lock().unwrap().finish(row, turn.clone());
        if row.operation == "steer" && row.state == "steered" {
            if let Some(turn) = turn {
                self.0.journal.lock().unwrap().patch(&row.id, |record| record.steered_into = Some(turn));
            }
        }
        if let Some(sender) = sender {
            let to_client = row.client.clone();
            let to_session = row.to.clone().unwrap_or_default();
            let arrives = row.operation == "start" && !matches!(row.state.as_str(), "failed" | "uncertain");
            let falls = row.state == "failed";
            let from_left = super::chain::sender_on_left(&self.0.journal.lock().unwrap().records, &row.id, &sender.id);
            self.emit_flight(flights::between(sender, &to_client, &to_session, from_left, arrives, falls));
        }
        row
    }

    fn emit_between(&self, from: &SessionView, to: &SessionView, arrives: bool, falls: bool) {
        self.emit_flight(flights::between(from, client_id(to.agent), &to.id, true, arrives, falls));
    }

    pub(super) fn gate(&self, id: &str) -> Arc<Mutex<()>> {
        let mut gates = self.0.gates.lock().unwrap();
        gates.retain(|_, gate| gate.strong_count() != 0);
        if let Some(gate) = gates.get(id).and_then(Weak::upgrade) { return gate; }
        let gate = Arc::new(Mutex::new(()));
        gates.insert(id.into(), Arc::downgrade(&gate));
        gate
    }
}
