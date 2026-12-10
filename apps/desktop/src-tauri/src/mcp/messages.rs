use super::{clients, commit::Commit, flights, journal::Record, sender::{client_id, parse_client, plain_id}, CallContext, McpHost, MessageReceipt};
use hud_core::{AgentKind, SessionView};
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
    pub(crate) fn workspace_sender(&self, context: &CallContext) -> Result<String, String> {
        let preferences = self.preferences();
        let sessions = self.delivery_sessions();
        let sender = context.identify(&sessions)?;
        if !preferences.enabled || sender.parent_session_id.is_some() || sender.id.starts_with("workspace-managed:")
            || !self.delivery_enabled(sender, &preferences) {
            return Err("This session cannot report back to the workbench.".into());
        }
        Ok(sender.id.clone())
    }

    pub(crate) fn workspace_receipt(&self, id: &str) -> Option<MessageReceipt> {
        self.0.journal.lock().ok()?.records.iter().find(|row| row.receipt.id == id).map(|row| row.receipt.clone())
    }

    /// The HUD composer: a target that starts with `{` asks for a new
    /// session, anything else is a session id it already sees.
    pub fn user_send(&self, to: &str, text: &str) -> Result<MessageReceipt, String> {
        if to.starts_with('{') { self.hud_start(to, text) } else { self.hud_send(to, text) }
    }

    pub(super) fn call_messaging(&self, name: &str, args: Value, context: &CallContext, attempt: &str, call: Option<&str>) -> Result<Value, String> {
        let mut sessions = self.delivery_sessions();
        match name {
            "list_sessions" => {
                let caller = self.resolve_sender(&mut sessions, context, name, &args).ok().cloned();
                Ok(self.list(&sessions, caller.as_ref()))
            }
            "list_models" => {
                let client = args["client"].as_str().map(|client| parse_client(client)
                    .filter(|client| clients::START_CLIENTS.contains(client) && *client != AgentKind::Kimi).ok_or("Unsupported model catalog client."))
                    .transpose()?;
                Ok(json!({"clients":clients::START_CLIENTS.iter().filter(|agent| **agent != AgentKind::Kimi && client.is_none_or(|client| client == **agent))
                    .map(|agent| clients::models(&self.0.directory, *agent, &sessions)).collect::<Vec<_>>()}))
            }
            "list_sent_messages" => {
                let from = self.resolve_sender(&mut sessions, context, name, &args)?;
                let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 50) as usize;
                Ok(json!({"messages":self.0.journal.lock().unwrap().recent(Some(&from.id), args["since"].as_i64(), limit)}))
            }
            "get_replies" => {
                let from = self.resolve_sender(&mut sessions, context, name, &args)?;
                let replies = self.0.journal.lock().unwrap().replies(&from.id, args["since"].as_i64().unwrap_or(i64::MIN))?;
                Ok(json!({"replies":replies}))
            }
            "send_message" | "start_session" => {
                let sender = self.resolve_sender(&mut sessions, context, name, &args)?.clone();
                if sender.parent_session_id.is_some() { return Err("A child session reports to its own parent.".into()); }
                let revision = super::chain::commit_of(&sender);
                let payload = super::journal::fingerprint(&serde_json::to_vec(&json!([name, &args])).map_err(|error| error.to_string())?);
                let attempt = args["request_id"].as_str().unwrap_or(attempt).to_owned();
                if !plain_id(&attempt) || attempt.len() > 120 { return Err("Invalid request id.".into()); }
                let sender_turn = context.codex_turn.as_deref().filter(|_| sender.agent == AgentKind::Codex);
                let result = if name == "send_message" {
                    let args = serde_json::from_value::<SendArguments>(args).map_err(|error| error.to_string())?;
                    self.agent_send(&sessions, &sender, sender_turn, &attempt, payload, call, revision.as_ref(), args)?
                } else {
                    let args = serde_json::from_value::<StartArguments>(args).map_err(|error| error.to_string())?;
                    self.agent_start(&sender, sender_turn, &attempt, payload, call, revision.as_ref(), args)?
                };
                Ok(result.result())
            }
            _ => Err("Unknown messaging tool.".into()),
        }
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
            journal.records.iter().find(|row| row.receipt.id == *id && row.receipt.to.as_deref() == Some(&sender.id)
                && !matches!(row.receipt.state.as_str(), "failed" | "cancelled" | "awaiting_pickup" | "expired"))
                .cloned().ok_or_else(|| "This session did not receive that message.".to_owned())
        }).transpose()?;
        let reply_sender = reply.as_ref().and_then(|row| row.receipt.from.clone());
        let to = args.to.clone().or(reply_sender.clone()).ok_or("Choose a target session from list_sessions.")?;
        let target = super::chain::resolve_target(sessions, &to)?.clone();
        if target.id == sender.id { return Err("Choose a different session.".into()); }
        if reply_sender.as_ref().is_some_and(|original| target.id != *original) {
            return Err("A reply must go to the original sender.".into());
        }
        if !self.delivery_enabled(&target, &preferences) {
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
        let pin = clients::pinned_route(&target, &preferences);
        let auto_steer = !steer && clients::permits_steer(&target, &preferences)
            && reply.as_ref().is_some_and(|row| super::chain::same_turn(&target, row));
        let operation = if steer || auto_steer { "steer" } else { "queue" };
        let (plain, ask) = super::chain::shape(&preferences, steer || auto_steer, args.require_reply, reply.is_some());
        let mut row = super::chain::receipt(Some(sender.id.clone()), Some(target.id.clone()), target.agent, args.reply_to.clone(), depth, operation);
        let mut record = Record::open(row.clone(), attempt, fingerprint.clone(), sender_turn.map(str::to_owned));
        record.chain = if chain_id.is_empty() { row.id.clone() } else { chain_id.clone() };
        record.asked = ask;
        record.call_id = call.map(str::to_owned);
        let text = super::chain::render(self.language(), sender, client_id(target.agent), &row, &args.text, ask, steer || auto_steer, preferences.steer_on_own, revision, plain);
        record.text_hash = super::journal::fingerprint(text.trim().as_bytes());
        if reply.is_some() && !steer && pin.is_none()
            && clients::reachability(&self.0.directory, &target, true, &preferences).0 == Some(false) {
            row.state = "awaiting_pickup".into();
            row.reason = Some("The original sender can retrieve this reply with get_replies.".into());
            record.receipt = row.clone();
            record.pull_reply = Some(args.text);
            journal.reserve(record)?;
            if let Some(parent) = row.reply_to.as_deref() { journal.note_reply(parent, &row.id); }
            return Ok(row);
        }
        journal.reserve(record)?;
        drop(journal);
        let gate = self.gate(&target.id);
        let _held = gate.lock().unwrap();
        let mut result = clients::send(&self.0.directory, &target, &row.id, &text, steer || auto_steer, plain, args.model.as_deref(), &preferences);
        if auto_steer && pin.is_none() && result.state == "failed" {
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
            result = clients::send(&self.0.directory, &target, &queued.id, &text, false, plain, args.model.as_deref(), &preferences);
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

    fn agent_start(&self, sender: &SessionView, sender_turn: Option<&str>, attempt: &str, fingerprint: String, call: Option<&str>, revision: Option<&Commit>, args: StartArguments) -> Result<MessageReceipt, String> {
        super::chain::validate_text(&args.text)?;
        let _ = &args.request_id;
        let preferences = self.preferences();
        let client = clients::START_CLIENTS.iter().copied().find(|client| clients::start_id(*client) == args.client)
            .ok_or("This client cannot start a local session.")?;
        if !preferences.allows(client_id(client)) {
            return Err("The user turned off messages to this client.".into());
        }
        if client == AgentKind::Kimi && (!preferences.kimi_desktop_delivery || args.model.is_some()) {
            return Err("Kimi Code Desktop requires its experimental delivery setting and uses its default model.".into());
        }
        if client == AgentKind::Antigravity && !preferences.antigravity_delivery {
            return Err("Antigravity CLI delivery requires its experimental delivery setting.".into());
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
        let accepted = super::chain::offered_folders(&preferences.start_folders, Some(sender));
        let folder = args.folder.as_deref().or(sender.cwd.as_deref()).unwrap_or("");
        let (plain, ask) = super::chain::shape(&preferences, false, args.require_reply, false);
        let mut row = super::chain::receipt(Some(sender.id.clone()), None, client, None, depth, "start");
        let path = if folder.is_empty() {
            let root = self.0.directory.join("session-workspaces");
            let path = root.join(&row.id);
            std::fs::create_dir_all(&path).map_err(|error| format!("Could not create the isolated workspace: {error}"))?;
            path
        } else {
            super::directory_exists(Path::new(folder)).filter(|path| accepted.contains(path))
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
        let result = clients::start(self, client, &row.id, &path, &text, args.model.as_deref(), args.reasoning_effort.as_deref());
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
            let arrives = row.operation == "start" && row.state == "started";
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{mcp::preferences::Route, test_support::TempDir};
    use hud_core::{HudStateManager, SessionSource, SessionStatus};

    #[test]
    fn mcp_and_session_list_use_the_desktops_pinned_route() {
        let temp = TempDir::new().unwrap();
        let manager = HudStateManager::new(Some(temp.path().join("config.json")), None, "hud-route-test");
        let host = McpHost::new(manager, temp.path().to_path_buf(), |_| {});
        let mut prefs = host.preferences();
        prefs.enabled = true;
        prefs.pin("codex-desktop", Some(Route::CodexOwner));
        host.update_preferences(prefs).unwrap();
        let make = |id: &str, agent| SessionView::new_base(
            id.into(), agent, "Fixture".into(), None, None, SessionStatus::Idle,
            String::new(), SessionSource::Hook, 0,
        );
        let sender = make("sender", AgentKind::ClaudeCode);
        let mut desktop = make("desktop-target", AgentKind::Codex);
        desktop.client_surface = Some("desktop".into());
        let sessions = [desktop];

        let row = &host.list(&sessions, None)["sessions"][0];
        assert_eq!(row["pinnedRoute"], "codex-owner");
        assert_eq!(row["reachable"], false);
        assert!(row["reason"].as_str().unwrap().contains("only inserts"));

        let args = serde_json::from_value(json!({"to": "desktop-target", "text": "hello"})).unwrap();
        let sent = host.agent_send(&sessions, &sender, None, "attempt", "fixture".into(), None, None, args).unwrap();
        assert_eq!(sent.state, "failed");
        assert!(sent.reason.unwrap().contains("codex-owner"));
    }
}
