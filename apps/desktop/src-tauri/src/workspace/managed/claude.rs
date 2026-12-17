use crate::workspace::permissions;
use super::{
    resident::{self, Deferred},
    rpc::Rpc,
    Control,
};
use crate::{
    mcp,
    workspace::store::{Chat, Store},
};
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{atomic::{AtomicU32, Ordering}, mpsc::Receiver},
    time::{Duration, Instant},
};
use uuid::Uuid;

struct Approval {
    request: Value,
    token: String,
    description: String,
    allow: bool,
    kind: &'static str,
}

struct McpTemp(PathBuf);

impl Drop for McpTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn mcp_arguments(config: Option<&str>) -> Vec<String> {
    match config {
        Some(path) => vec!["--mcp-config".into(), path.into(), "--strict-mcp-config".into()],
        None => Vec::new(),
    }
}

pub(super) struct Session {
    pub pipe: Rpc,
    pub native: String,
    bound: bool,
    _mcp_config: Option<McpTemp>,
}

pub(super) fn open(
    store: &Store,
    _chat: &str,
    entry: &Chat,
    token: Option<&str>,
    controls: &Receiver<Control>,
    deferred: &Deferred,
    pid: &AtomicU32,
) -> Result<Session, String> {
    resident::poll_open(controls, deferred)?;
    if !mcp::claude_project_trusted(Path::new(&entry.cwd)) {
        return Err("Open this folder in Claude Code and confirm its project trust prompt before using a managed chat.".into());
    }
    let saved = hud_core::clients::saved_program_path("claude-code");
    let executable = hud_core::clients::run_program("claude-code", saved.as_deref())
        .or_else(mcp::claude_executable)
        .ok_or("Claude Code CLI was not found. Configure it in Harness management.")?;
    let native = entry.native.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let mcp = match token {
        Some(token) => Some(McpTemp(PathBuf::from(merged_mcp(store, &entry.cwd, token, &native)?))),
        None => None,
    };
    let mut command = Command::new(executable);
    command.args(["--print", "--verbose", "--input-format", "stream-json", "--output-format", "stream-json",
        "--include-partial-messages", "--permission-mode", "manual", "--permission-prompt-tool", "stdio"])
        .args([if entry.native.is_some() { "--resume" } else { "--session-id" }, &native])
        .env_remove("CLAUDECODE")
        .env("CLAUDE_CODE_ENTRYPOINT", "sdk-ts");
    if let Some(model) = super::driver::safe_token(entry.model.as_deref()) {
        command.args(["--model", model]);
    }
    if let Some(file) = &mcp {
        let path = file.0.to_string_lossy().into_owned();
        command.args(mcp_arguments(Some(&path)));
    }
    let mut pipe = Rpc::spawn(&mut command, &entry.cwd, "Claude Code")?;
    pid.store(pipe.pid(), Ordering::SeqCst);
    control(&mut pipe, "hud-initialize", "initialize")?;
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        resident::poll_open(controls, deferred)?;
        if Instant::now() >= deadline { return Err("Claude Code did not confirm initialization.".into()); }
        let Some(message) = pipe.receive(Duration::from_millis(150))? else { continue };
        if message["response"]["request_id"] == "hud-initialize" {
            if message["response"]["subtype"] != "success" { return Err("Claude Code initialization was rejected.".into()); }
            break;
        }
    }
    Ok(Session { pipe, native, bound: false, _mcp_config: mcp })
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
    let bound = &mut session.bound;
    let pipe = &mut session.pipe;
    pipe.write(json!({"type":"user","session_id":native,"parent_tool_use_id":null,
        "message":{"role":"user","content":crate::workspace::attachments::claude_content(text)}}))?;
    let mut approvals = VecDeque::<Approval>::new();
    let mut stopping = None::<Instant>;
    let mut streaming = None::<String>;
    let mut seen = HashSet::<String>::new();
    loop {
        for action in controls.try_iter() {
            match action {
                Control::Evict => return Err(super::EVICTED.into()),
                Control::Stop if stopping.is_none() => {
                    crate::hud_attention::withdraw(chat, request);
                    control(pipe, "hud-stop", "interrupt")?;
                    stopping = Some(Instant::now());
                    publish(store, chat, request, &approvals, stopping)?;
                }
                Control::Decide { token, accept, body, receipt } if stopping.is_none() => {
                    if let Some(index) = approvals.iter().position(|item| item.token == token && (!accept || item.allow)) {
                        let item = approvals.remove(index).expect("approval exists");
                        answer(pipe, &item.request, claude_reply(accept, body.as_ref(), &item.request))?;
                        permissions::record(store, chat, &token, shell_command(&item.request), &item.description, accept, body.as_ref())?;
                        publish(store, chat, request, &approvals, stopping)?;
                        if let Some(receipt) = receipt { let _ = receipt.send(super::DecideReceipt::Written); }
                    } else if let Some(receipt) = receipt {
                        let _ = receipt.send(super::DecideReceipt::Rejected);
                    }
                }
                Control::Decide { receipt, .. } => { if let Some(tx) = receipt { let _ = tx.send(super::DecideReceipt::Rejected); } }
                Control::Steer { request, text } => {
                    if resident::steer_route(false, true, false) == "queue" {
                        let _ = store.enqueue(chat, &request, &text, "steer");
                    }
                }
                other => resident::hold(deferred, other),
            }
        }
        if stopping.is_some_and(|time| time.elapsed() > Duration::from_secs(25)) {
            return Ok(("interrupted", Some("Claude Code did not confirm interruption before its managed process was closed.".into())));
        }
        let Some(message) = pipe.receive(Duration::from_millis(150))? else { continue };
        if message["session_id"].as_str().is_some_and(|id| id != native) { continue; }
        match message["type"].as_str() {
            Some("system") if message["subtype"] == "init" && message["session_id"] == native => {
                store.bind_chat(chat, &native)?;
                *bound = true;
            }
            Some("control_request") if message["request"]["subtype"] == "can_use_tool" => {
                let info = &message["request"];
                let tool = info["tool_name"].as_str().unwrap_or("Tool");
                let input = info["input"].as_object().map(|_| info["input"].to_string()).unwrap_or_default();
                let kind = tool_kind(tool);
                let allow = tool_allow(kind, *bound, input.len());
                let description = format!("{tool}\n{}", input.chars().take(10000).collect::<String>());
                let token = Uuid::new_v4().to_string();
                if stopping.is_none() && allow && permissions::auto(store, chat, shell_command(&message), &description) {
                    answer(pipe, &message, claude_reply(true, None, &message))?;
                    permissions::record(store, chat, &token, None, &description, true, Some(&json!({"remember":"auto"})))?;
                    continue;
                }
                approvals.push_back(Approval { request: message, token, description, allow, kind });
                publish(store, chat, request, &approvals, stopping)?;
            }
            Some("control_request") => pipe.write(json!({"type":"control_response","response":{"subtype":"error",
                "request_id":message["request_id"],"error":"Unsupported Agent HUD control request."}}))?,
            Some("control_cancel_request") => {
                approvals.retain(|entry| entry.request["request_id"] != message["request_id"]);
                publish(store, chat, request, &approvals, stopping)?;
            }
            Some("stream_event") if message["parent_tool_use_id"].is_null() => {
                let event = &message["event"];
                if event["type"] == "message_start" { streaming = event["message"]["id"].as_str().map(str::to_owned); }
                if let (Some(id), Some(delta)) = (streaming.as_deref(), event["delta"]["text"].as_str()) {
                    seen.insert(id.to_owned());
                    store.chat_message(chat, &format!("{request}:{id}"), "assistant", delta, true)?;
                }
                if let (Some(id), Some(delta)) = (streaming.as_deref(), event["delta"]["thinking"].as_str()) {
                    store.chat_rich(chat, &format!("{request}:{id}:think"), "thinking", delta, "thinking", None, true)?;
                }
            }
            Some("assistant" | "user") if message["parent_tool_use_id"].is_null() => {
                let content = &message["message"];
                let id = content["id"].as_str().or_else(|| message["uuid"].as_str()).unwrap_or("assistant");
                if let Some(parts) = content["content"].as_array() {
                    let text = parts.iter().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n");
                    if message["type"] == "assistant" && !text.is_empty() && seen.insert(id.to_owned()) {
                        store.chat_message(chat, &format!("{request}:{id}"), "assistant", &text, false)?;
                    }
                    for part in parts.iter().filter(|part| part["type"] == "tool_use" || part["type"] == "tool_result") {
                        if let Some(id) = part["id"].as_str().or_else(|| part["tool_use_id"].as_str()) {
                            let tool = part["name"].as_str().unwrap_or("tool");
                            let content = json_text(&part["content"]);
                            let output = if content.is_empty() { json_text(&part["input"]) } else { content };
                            let body = format!("{tool}\n{}", output.chars().take(16_000).collect::<String>());
                            let meta = serde_json::to_string(&json!({"name":tool,"isError":part["is_error"] == true})).ok();
                            store.chat_rich(chat, &format!("{request}:{id}"), "tool", &body, "tool", meta.as_deref(), false)?;
                        }
                    }
                }
            }
            Some("result") => {
                if stopping.is_some() { return Ok(("interrupted", None)); }
                if message["is_error"] == true || message["subtype"] != "success" || !*bound {
                    let error = message["errors"][0].as_str().or_else(|| message["result"].as_str()).unwrap_or("Claude Code returned a failed run.");
                    return Ok(("failed", Some(error.chars().take(600).collect())));
                }
                if seen.is_empty() {
                    if let Some(text) = message["result"].as_str().filter(|text| !text.is_empty()) {
                        store.chat_message(chat, &format!("{request}:result"), "assistant", text, false)?;
                    }
                }
                return Ok(("idle", None));
            }
            _ => {}
        }
    }
}

fn merged_mcp(store: &Store, cwd: &str, token: &str, native: &str) -> Result<String, String> {
    let executable = std::env::current_exe().map_err(|err| err.to_string())?;
    let injected = json!({"mcpServers":{"agent-hud":{"type":"stdio","command":executable,"args":["--mcp","--client","claude"],
        "env":{"AGENT_HUD_MANAGED_TOKEN":token,"CLAUDE_CODE_SESSION_ID":native}}}});
    let (merged, warning) = super::mcp_merge::from_disk(Path::new(cwd), injected);
    if let Some(warning) = warning { tracing::warn!("{warning}"); }
    let dir = store.0.parent().ok_or("The workbench data folder is unavailable.")?.join("claude-mcp");
    hud_platform_win::acl::private_directory(&dir)?;
    let path = dir.join(format!("{}.json", Uuid::new_v4()));
    let mut file = hud_platform_win::acl::private_file(&path, true).map_err(|err| err.to_string())?;
    let body = serde_json::to_string(&merged).map_err(|err| err.to_string())?;
    if let Err(error) = file.write_all(body.as_bytes()) {
        let _ = std::fs::remove_file(&path);
        return Err(error.to_string());
    }
    Ok(path.to_string_lossy().into_owned())
}

fn control(pipe: &mut Rpc, id: &str, subtype: &str) -> Result<(), String> {
    pipe.write(json!({"type":"control_request","request_id":id,"request":{"subtype":subtype}}))
}

fn tool_kind(tool: &str) -> &'static str {
    match tool {
        "AskUserQuestion" => "question",
        "ExitPlanMode" => "plan",
        _ => "command",
    }
}

fn tool_allow(kind: &str, bound: bool, input_len: usize) -> bool {
    bound && (kind != "command" || (input_len > 0 && input_len <= 10000))
}

fn claude_reply(accept: bool, body: Option<&Value>, request: &Value) -> Value {
    if !accept {
        let message = body.and_then(|body| body["feedback"].as_str()).unwrap_or("The user declined this request in Agent HUD.");
        return json!({"behavior":"deny","message":message});
    }
    let updated = match body.and_then(|body| body["kind"].as_str()) {
        Some("question") => question_input(request, body.and_then(|body| body.get("answers")).unwrap_or(&json!({}))),
        _ => request["request"]["input"].clone(),
    };
    json!({"behavior":"allow","updatedInput":updated})
}

fn json_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn question_input(request: &Value, answers: &Value) -> Value {
    let mut input = request["request"]["input"].clone();
    if !input.is_object() { input = json!({}); }
    let mut written = serde_json::Map::new();
    if let Some(questions) = input.get("questions").and_then(|item| item.as_array()) {
        for question in questions {
            let prompt = question["question"].as_str().unwrap_or("");
            let key = question["id"].as_str().filter(|id| !id.trim().is_empty()).unwrap_or(prompt);
            let answer = answers.get(key).or_else(|| answers.get(prompt)).or_else(|| answers.get("text"));
            let text = answer.map(json_text).unwrap_or_default();
            if !text.is_empty() && !prompt.is_empty() {
                written.insert(prompt.to_owned(), json!(text));
            }
        }
    }
    if let Some(obj) = input.as_object_mut() {
        obj.insert("answers".into(), Value::Object(written));
    }
    input
}

fn answer(pipe: &mut Rpc, request: &Value, result: Value) -> Result<(), String> {
    pipe.write(json!({"type":"control_response","response":{"subtype":"success","request_id":request["request_id"],"response":result}}))
}

fn shell_command(message: &Value) -> Option<&str> {
    let request = &message["request"];
    (request["tool_name"] == "Bash" && request["input"]["cwd"].is_null()
        && request["input"]["dangerouslyDisableSandbox"] != true)
        .then(|| request["input"]["command"].as_str()).flatten()
}

fn publish(store: &Store, chat: &str, request: &str, approvals: &VecDeque<Approval>, stopping: Option<Instant>) -> Result<(), String> {
    if stopping.is_some() { return store.chat_state(chat, "stopping", None, None); }
    if let Some(item) = approvals.front() {
        crate::hud_attention::note_managed(chat, &item.token, request, &item.description, item.allow && item.kind != "question", permissions::high_risk(&item.description), store.attention_info(chat, request, None));
        return store.chat_state(chat, "approval", None, Some(&json!({
            "token": item.token, "description": item.description, "allow": item.allow, "kind": item.kind,
            "high_risk": permissions::high_risk(&item.description),
            "remember": item.allow && permissions::scope_allowed(shell_command(&item.request), &item.description),
        })));
    }
    crate::hud_attention::withdraw(chat, request);
    store.chat_state(chat, "running", None, None)
}

#[cfg(test)]
mod tests {
    use super::{mcp_arguments, McpTemp};

    #[test]
    fn questions_and_plans_stay_open_for_a_bound_session() {
        assert_eq!(super::tool_kind("AskUserQuestion"), "question");
        assert_eq!(super::tool_kind("ExitPlanMode"), "plan");
        assert!(super::tool_allow("question", true, 0));
        assert!(super::tool_allow("plan", true, 0));
        assert!(!super::tool_allow("command", true, 0));
        let request = serde_json::json!({"request":{"input":{"questions":[{"id":"q","question":"Go?"}],"meta":"keep"}}});
        let reply = super::claude_reply(true, Some(&serde_json::json!({"kind":"question","answers":{"q":"yes"}})), &request);
        assert_eq!(reply["updatedInput"]["answers"]["Go?"], "yes");
        assert_eq!(reply["updatedInput"]["meta"], "keep");
        assert_eq!(reply["updatedInput"]["questions"][0]["id"], "q");
        assert_eq!(super::json_text(&serde_json::json!({"command":"ls"})), "{\"command\":\"ls\"}");
        let denied = super::claude_reply(false, Some(&serde_json::json!({"kind":"plan","feedback":"narrow it"})), &serde_json::json!({}));
        assert_eq!(denied["message"], "narrow it");
    }

    #[test]
    fn ordinary_sessions_do_not_force_strict_mcp_config() {
        assert!(mcp_arguments(None).is_empty());
        let args = mcp_arguments(Some("C:\\agent-hud\\claude.json"));
        assert_eq!(args, ["--mcp-config", "C:\\agent-hud\\claude.json", "--strict-mcp-config"]);
    }

    #[test]
    fn temporary_mcp_json_is_deleted_with_the_session_guard() {
        let path = std::env::temp_dir().join(format!("agent-hud-mcp-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&path, "{}").unwrap();
        {
            let _guard = McpTemp(path.clone());
            assert!(path.exists());
        }
        assert!(!path.exists());
    }
}
