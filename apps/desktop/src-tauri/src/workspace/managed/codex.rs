use crate::workspace::permissions;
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
    kind: String,
    requested: Value,
    command: Option<String>,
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
    let call = server.send("turn/start", json!({"threadId":native,"input":crate::workspace::attachments::codex_input(text)}))?;
    let mut turn_id = None::<String>;
    let mut pending_steer = None::<(u64, String, String)>;
    let mut stopped = None::<Instant>;
    let mut stop = false;
    let mut approvals: VecDeque<Approval> = VecDeque::new();
    let began = Instant::now();
    loop {
        for control in controls.try_iter() {
            match control {
                Control::Stop => { stop = true; crate::hud_attention::withdraw(chat, request); }
                Control::Evict => return Err(super::EVICTED.into()),
                Control::Decide { token, accept, body, receipt } => {
                    if let Some(index) = approvals.iter().position(|item| !stop && item.token == token && (!accept || item.allow)) {
                        let approval = approvals.remove(index).expect("index came from approval list");
                        let result = codex_result(&approval.kind, accept, body.as_ref(), &approval.requested);
                        server.write(json!({"id":approval.id,"result":result}))?;
                        permissions::record(store, chat, &token, approval.command.as_deref(), &approval.description, accept, body.as_ref())?;
                        publish_approval(store, chat, request, &approvals, stop)?;
                        if let Some(receipt) = receipt { let _ = receipt.send(super::DecideReceipt::Written); }
                    } else if let Some(receipt) = receipt {
                        let _ = receipt.send(super::DecideReceipt::Rejected);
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
                    let item = approval(store, chat, &message, method);
                    if !stop && item.allow && permissions::auto(store, chat, item.command.as_deref(), &item.description) {
                        server.write(json!({"id":item.id,"result":{"decision":"accept"}}))?;
                        permissions::record(store, chat, &item.token, None, &item.description, true, Some(&json!({"remember":"auto"})))?;
                        continue;
                    }
                    approvals.push_back(item);
                    publish_approval(store, chat, request, &approvals, stop)?;
                }
                "item/permissions/requestApproval" => {
                    approvals.push_back(card(&message, "permissions"));
                    publish_approval(store, chat, request, &approvals, stop)?;
                }
                "mcpServer/elicitation/request" => {
                    approvals.push_back(card(&message, "elicitation"));
                    publish_approval(store, chat, request, &approvals, stop)?;
                }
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
                publish_approval(store, chat, request, &approvals, stop)?;
            }
            "item/agentMessage/delta" => {
                if let (Some(item), Some(delta)) = (params["itemId"].as_str(), params["delta"].as_str()) {
                    store.chat_message(chat, &format!("{request}:{item}"), "assistant", delta, true)?;
                }
            }
            "item/commandExecution/outputDelta" | "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
                if let Some(delta) = params["delta"].as_str() {
                    let key = params["itemId"].as_str().unwrap_or("delta");
                    let thinking = method.contains("reasoning");
                    store.chat_rich(chat, &format!("{request}:{key}:live"), if thinking { "thinking" } else { "tool" }, delta, if thinking { "thinking" } else { "tool" }, None, true)?;
                }
            }
            "item/started" | "item/completed" => record_item(store, chat, request, &params["item"], method == "item/completed")?,
            "turn/completed" => {
                let kind = match params["turn"]["status"].as_str() {
                    Some("completed") => "completed",
                    Some("interrupted") => "stopped",
                    _ => "error",
                };
                return Ok(match kind {
                    "completed" => ("idle", None),
                    "stopped" => ("interrupted", None),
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
        Some(turn_id) => server.send("turn/steer", json!({"threadId":native,"turnId":turn_id,"input":crate::workspace::attachments::codex_input(&text)})).ok(),
        None => None,
    };
    if resident::steer_route(true, turn_id.is_some(), sent.is_some()) == "queue" {
        let _ = store.enqueue(chat, &request, &text, "steer");
    } else if let Some(id) = sent {
        *pending = Some((id, request, text));
    }
    Ok(())
}

fn publish_approval(store: &Store, chat: &str, request: &str, queue: &VecDeque<Approval>, stopping: bool) -> Result<(), String> {
    if stopping { return store.chat_state(chat, "stopping", None, None); }
    if let Some(next) = queue.front() {
        crate::hud_attention::note_managed(chat, &next.token, request, &next.description, next.allow && next.kind != "elicitation", permissions::high_risk(&next.description), store.attention_info(chat, request, None));
        return store.chat_state(chat, "approval", None, Some(&json!({
            "token": next.token, "description": next.description, "allow": next.allow, "kind": next.kind,
            "high_risk": permissions::high_risk(&next.description),
            "remember": next.allow && permissions::scope_allowed(next.command.as_deref(), &next.description),
            "permissions": next.requested,
        })));
    }
    crate::hud_attention::withdraw(chat, request);
    store.chat_state(chat, "running", None, None)
}

fn approval(store: &Store, chat: &str, message: &Value, method: &str) -> Approval {
    let params = &message["params"];
    let details = [params["command"].as_str(), params["networkApprovalContext"]["host"].as_str(), params["grantRoot"].as_str(), params["reason"].as_str()]
        .into_iter().flatten().collect::<Vec<_>>().join("\n");
    let allow = params["availableDecisions"].as_array().is_none_or(|decisions| decisions.iter().any(|decision| decision == "accept"));
    let kind = if method.contains("fileChange") { "file_change" } else { "command" };
    let command = (kind == "command" && params["networkApprovalContext"].is_null() && params["additionalPermissions"].is_null()
        && permissions::same_cwd(store, chat, params["cwd"].as_str()))
        .then(|| params["command"].as_str()).flatten().map(str::to_owned);
    Approval { id: message["id"].clone(), token: Uuid::new_v4().to_string(), description: format!("{kind}\n{details}"), allow, kind: kind.into(), requested: Value::Null, command }
}

fn card(message: &Value, kind: &str) -> Approval {
    let params = &message["params"];
    let description = params.to_string().chars().take(4000).collect::<String>();
    Approval {
        id: message["id"].clone(),
        token: Uuid::new_v4().to_string(),
        description: format!("{kind}\n{description}"),
        allow: true,
        kind: kind.to_owned(),
        requested: params["permissions"].clone(),
        command: None,
    }
}

fn granted_permissions(body: Option<&Value>, requested: &Value) -> Value {
    let provided = body.and_then(|body| body.get("permissions")).cloned().unwrap_or(Value::Null);
    if provided.as_object().is_some_and(|map| !map.is_empty()) { provided } else { requested.clone() }
}

pub(super) fn codex_result(kind: &str, accept: bool, body: Option<&Value>, requested: &Value) -> Value {
    match kind {
        "permissions" => json!({
            "permissions": if accept { granted_permissions(body, requested) } else { json!({}) },
            "scope": body.and_then(|body| body["scope"].as_str()).unwrap_or("turn"),
        }),
        "elicitation" => json!({
            "action": if accept { body.and_then(|body| body["action"].as_str()).unwrap_or("accept") } else { "decline" },
            "content": body.and_then(|body| body.get("content")).cloned(),
        }),
        _ => json!({"decision": if accept { "accept" } else { "decline" }}),
    }
}

fn record_item(store: &Store, chat: &str, request: &str, item: &Value, complete: bool) -> Result<(), String> {
    let Some(id) = item["id"].as_str() else { return Ok(()) };
    let (role, kind, text) = match item["type"].as_str() {
        Some("agentMessage") if complete => ("assistant", "text", item["text"].as_str().unwrap_or_default().to_owned()),
        Some("reasoning") => ("thinking", "thinking", item["text"].as_str().or_else(|| item["summary"].as_str()).unwrap_or_default().to_owned()),
        Some("commandExecution") => {
            let output = item["aggregatedOutput"].as_str().or_else(|| item["output"].as_str()).unwrap_or("");
            let exit = item["exitCode"].as_i64().map(|code| format!(" exit {code}")).unwrap_or_default();
            ("tool", "tool", format!("{}{} · {}\n{}", item["status"].as_str().unwrap_or("running"), exit, item["command"].as_str().unwrap_or("Command"), output.chars().take(16_000).collect::<String>()))
        }
        Some("fileChange") => {
            let files = item["changes"].as_array().map(|rows| rows.iter().filter_map(|row| row["path"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
            ("tool", "tool", format!("fileChange · {}\n{files}", item["status"].as_str().unwrap_or("running")))
        }
        Some("mcpToolCall" | "webSearch") => ("tool", "tool", format!("{} · {}", item["type"].as_str().unwrap_or("Tool"), item["status"].as_str().unwrap_or(if complete { "completed" } else { "running" }))),
        _ => return Ok(()),
    };
    if text.trim().is_empty() { return Ok(()); }
    let meta = serde_json::to_string(&json!({"type": item["type"], "files": item["changes"]})).ok();
    store.chat_rich(chat, &format!("{request}:{id}"), role, &text, kind, meta.as_deref(), false)
}

#[cfg(test)]
mod tests {
    use super::codex_result;
    use serde_json::json;

    #[test]
    fn permission_and_elicitation_wait_for_the_person() {
        let granted = codex_result("permissions", true, Some(&json!({"permissions":{"fs":"allow"},"scope":"session"})), &json!({}));
        assert_eq!(granted["permissions"]["fs"], "allow");
        assert_eq!(granted["scope"], "session");
        let empty = codex_result("permissions", true, Some(&json!({"permissions":{},"scope":"turn"})), &json!({"fs":"write"}));
        assert_eq!(empty["permissions"]["fs"], "write");
        assert_eq!(empty["scope"], "turn");
        let session = codex_result("permissions", true, Some(&json!({"permissions":{},"scope":"session"})), &json!({"fs":"write"}));
        assert_eq!(session["scope"], "session");
        let declined = codex_result("elicitation", false, None, &json!({}));
        assert_eq!(declined["action"], "decline");
        let accepted = codex_result("elicitation", true, Some(&json!({"action":"accept","content":{"name":"Ada"}})), &json!({}));
        assert_eq!(accepted["action"], "accept");
        assert_eq!(accepted["content"]["name"], "Ada");
    }
}
