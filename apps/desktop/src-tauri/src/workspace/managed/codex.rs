use super::{
    resident::{self, Deferred},
    rpc::{self, Rpc},
    Control,
};
use crate::workspace::store::{Chat, Store};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{atomic::{AtomicU32, Ordering}, mpsc::Receiver},
    time::{Duration, Instant},
};
use uuid::Uuid;

struct Approval {
    id: Value,
    token: String,
    description: String,
    allow: bool,
}

pub(super) struct Session {
    pub server: Rpc,
    pub native: String,
}

pub(super) fn open(
    store: &Store,
    chat: &str,
    entry: &Chat,
    token: Option<&str>,
    controls: &Receiver<Control>,
    deferred: &Deferred,
    pid: &AtomicU32,
) -> Result<Session, String> {
    resident::poll_open(controls, deferred)?;
    let saved = hud_core::clients::saved_program_path("codex");
    let executable = hud_core::clients::run_program("codex", saved.as_deref())
        .ok_or("Codex CLI was not found. Configure it in Harness management.")?;
    let mut server = Rpc::open(&executable, &entry.cwd, token)?;
    pid.store(server.pid(), Ordering::SeqCst);
    let mut params = json!({"cwd":entry.cwd,"sandbox":entry.sandbox,"approvalPolicy":entry.approval,"approvalsReviewer":"user"});
    if let Some(model) = super::driver::safe_token(entry.model.as_deref()) { params["model"] = json!(model); }
    if let Some(effort) = super::driver::safe_token(entry.reasoning.as_deref()) { params["reasoningEffort"] = json!(effort); }
    let thread = if let Some(native) = &entry.native {
        params["threadId"] = json!(native);
        params["excludeTurns"] = true.into();
        server.request("thread/resume", params)?
    } else {
        params["ephemeral"] = false.into();
        server.request("thread/start", params)?
    };
    let native = thread["thread"]["id"].as_str().filter(|id| !id.is_empty() && id.len() <= 256)
        .ok_or("Codex did not return a thread id.")?;
    store.bind_chat(chat, native)?;
    resident::poll_open(controls, deferred)?;
    Ok(Session { native: native.to_owned(), server })
}

pub(super) fn turn(
    session: &mut Session,
    store: &Store,
    chat: &str,
    request: &str,
    text: &str,
    controls: &Receiver<Control>,
    deferred: &Deferred,
) -> Result<(&'static str, Option<String>), String> {
    let native = session.native.clone();
    let server = &mut session.server;
    let call = server.send("turn/start", json!({"threadId":native,"input":[{"type":"text","text":text,"text_elements":[]}]}))?;
    let mut turn_id = None::<String>;
    let mut pending_steer = None::<(u64, String, String)>;
    let mut stopped = None::<Instant>;
    let mut stop = false;
    let mut approvals: VecDeque<Approval> = VecDeque::new();
    let began = Instant::now();
    loop {
        for control in controls.try_iter() {
            match control {
                Control::Stop => stop = true,
                Control::Evict => return Err(super::EVICTED.into()),
                Control::Decide { token, accept } => {
                    if let Some(index) = approvals.iter().position(|item| item.token == token && (!accept || item.allow)) {
                        let approval = approvals.remove(index).expect("index came from approval list");
                        server.write(json!({"id":approval.id,"result":{"decision":if accept {"accept"} else {"decline"}}}))?;
                        publish_approval(store, chat, &approvals, stop)?;
                    }
                }
                Control::Steer { request, text } => steer(server, store, chat, &native, turn_id.as_deref(), request, text, &mut pending_steer)?,
                other => resident::hold(deferred, other),
            }
        }
        if stop && stopped.is_none() {
            if let Some(turn_id) = &turn_id {
                server.send("turn/interrupt", json!({"threadId":native,"turnId":turn_id}))?;
                stopped = Some(Instant::now());
                store.chat_state(chat, "stopping", None, None)?;
            }
        }
        if stopped.is_some_and(|at| at.elapsed() > Duration::from_secs(25)) {
            return Err("Codex did not confirm the stop request.".into());
        }
        if turn_id.is_none() && began.elapsed() > Duration::from_secs(40) {
            return Err("Codex did not confirm that it started the turn.".into());
        }
        let Some(message) = server.receive(Duration::from_millis(150))? else { continue };
        if let Some((id, queued_request, queued_text)) = pending_steer.clone() {
            if message["id"].as_u64() == Some(id) && message["method"].is_null() {
                pending_steer = None;
                if !message["error"].is_null() {
                    let _ = store.enqueue(chat, &queued_request, &queued_text, "steer");
                }
                continue;
            }
        }
        if message["id"].as_u64() == Some(call) && message["method"].is_null() {
            let response = rpc::result(message)?;
            turn_id = response["turn"]["id"].as_str().map(str::to_owned).or(turn_id);
            continue;
        }
        let Some(method) = message["method"].as_str() else { continue };
        let params = &message["params"];
        if params["threadId"].as_str().is_some_and(|id| id != native) { continue; }
        if message.get("id").is_some() {
            match method {
                "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                    if params["threadId"].as_str() != Some(native.as_str()) || params["turnId"].as_str().is_none()
                        || turn_id.as_deref().is_some_and(|id| params["turnId"].as_str() != Some(id))
                    {
                        server.unsupported(&message)?;
                        continue;
                    }
                    if turn_id.is_none() { turn_id = params["turnId"].as_str().map(str::to_owned); }
                    approvals.push_back(approval(&message, method));
                    publish_approval(store, chat, &approvals, stop)?;
                }
                "item/permissions/requestApproval" => server.write(json!({"id":message["id"],"result":{"permissions":{},"scope":"turn"}}))?,
                "mcpServer/elicitation/request" => server.write(json!({"id":message["id"],"result":{"action":"decline","content":null}}))?,
                _ => server.unsupported(&message)?,
            }
            continue;
        }
        let event_turn = params["turnId"].as_str().or_else(|| params["turn"]["id"].as_str());
        if event_turn.zip(turn_id.as_deref()).is_some_and(|(observed, active)| observed != active) { continue; }
        match method {
            "turn/started" => turn_id = event_turn.map(str::to_owned).or(turn_id),
            "serverRequest/resolved" => {
                approvals.retain(|entry| entry.id != params["requestId"]);
                publish_approval(store, chat, &approvals, stop)?;
            }
            "item/agentMessage/delta" => {
                if let (Some(item), Some(delta)) = (params["itemId"].as_str(), params["delta"].as_str()) {
                    store.chat_message(chat, &format!("{request}:{item}"), "assistant", delta, true)?;
                }
            }
            "item/started" | "item/completed" => record_item(store, chat, request, &params["item"], method == "item/completed")?,
            "turn/completed" => {
                return Ok(match params["turn"]["status"].as_str() {
                    Some("completed") => ("idle", None),
                    Some("interrupted") => ("interrupted", None),
                    _ => ("failed", Some(params["turn"]["error"]["message"].as_str().unwrap_or("Codex reported a failed turn.").chars().take(600).collect())),
                })
            }
            _ => {}
        }
    }
}

fn steer(
    server: &mut Rpc,
    store: &Store,
    chat: &str,
    native: &str,
    turn_id: Option<&str>,
    request: String,
    text: String,
    pending: &mut Option<(u64, String, String)>,
) -> Result<(), String> {
    let sent = match turn_id {
        Some(turn_id) => server.send("turn/steer", json!({"threadId":native,"turnId":turn_id,"input":[{"type":"text","text":text.clone(),"text_elements":[]}]})).ok(),
        None => None,
    };
    if resident::steer_route(true, turn_id.is_some(), sent.is_some()) == "queue" {
        let _ = store.enqueue(chat, &request, &text, "steer");
    } else if let Some(id) = sent {
        *pending = Some((id, request, text));
    }
    Ok(())
}

fn publish_approval(store: &Store, chat: &str, queue: &VecDeque<Approval>, stopping: bool) -> Result<(), String> {
    if stopping { return store.chat_state(chat, "stopping", None, None); }
    if let Some(next) = queue.front() {
        return store.chat_state(chat, "approval", None, Some(&json!({
            "token": next.token, "description": next.description, "allow": next.allow,
            "high_risk": crate::workspace::permissions::high_risk(&next.description),
        })));
    }
    store.chat_state(chat, "running", None, None)
}

fn approval(message: &Value, method: &str) -> Approval {
    let params = &message["params"];
    let details = [params["command"].as_str(), params["networkApprovalContext"]["host"].as_str(), params["grantRoot"].as_str(), params["reason"].as_str()]
        .into_iter().flatten().collect::<Vec<_>>().join("\n");
    let allow = params["availableDecisions"].as_array().is_none_or(|decisions| decisions.iter().any(|decision| decision == "accept"));
    let kind = if method.contains("fileChange") { "File change" } else { "Command execution" };
    Approval { id: message["id"].clone(), token: Uuid::new_v4().to_string(), description: format!("{kind}\n{details}"), allow }
}

fn record_item(store: &Store, chat: &str, request: &str, item: &Value, complete: bool) -> Result<(), String> {
    let Some(id) = item["id"].as_str() else { return Ok(()) };
    let (role, text) = match item["type"].as_str() {
        Some("agentMessage") if complete => ("assistant", item["text"].as_str().unwrap_or_default().to_owned()),
        Some("commandExecution") => ("tool", format!("{} · {}", item["status"].as_str().unwrap_or("running"), item["command"].as_str().unwrap_or("Command"))),
        Some("fileChange" | "mcpToolCall" | "webSearch") => ("tool", format!("{} · {}", item["type"].as_str().unwrap_or("Tool"), item["status"].as_str().unwrap_or(if complete { "completed" } else { "running" }))),
        _ => return Ok(()),
    };
    if text.is_empty() { return Ok(()); }
    store.chat_message(chat, &format!("{request}:{id}"), role, &text, false)
}
