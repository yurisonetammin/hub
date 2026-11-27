//! Codex Desktop Windows Named Pipe IPC bridge (`\\.\pipe\codex-ipc`).
//! Connects with same-user Windows SID verification, 4-byte LE JSON framing,
//! native approval forwarding via `on_approval`, and fail-open reconnect backoff.
use hud_core::ApprovalDecision;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;
use windows_sys::Win32::Foundation::{ERROR_PIPE_BUSY, HANDLE};
use windows_sys::Win32::Security::{EqualSid, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

pub const CODEX_DESKTOP_PIPE: &str = r"\\.\pipe\codex-ipc";
const ELICITATION_REPLY_METHOD: &str = "thread-follower-submit-mcp-server-elicitation-response";
const MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;

/// Native approval or question request forwarded from Codex Desktop IPC.
#[derive(Debug, Clone)]
pub struct CodexNativeApproval {
    pub session_id: String,
    pub cwd: Option<String>,
    pub pid: Option<u32>,
    pub title_hint: Option<String>,
    pub tool_name: String,
    pub summary: String,
    pub raw_args: Value,
    pub timeout_secs: Option<u64>,
}

/// Callback invoked when Codex Desktop emits an approval or user-input request.
pub type CodexApprovalCallback =
    Arc<dyn Fn(CodexNativeApproval) -> oneshot::Receiver<ApprovalDecision> + Send + Sync>;

#[derive(Debug, Clone)]
struct PendingReply {
    dedup_key: String,
    thread_id: String,
    owner_id: String,
    request_id: Value,
    scopes: Vec<String>,
    is_elicitation: bool,
    approval: CodexNativeApproval,
}

/// Starts the background Codex Desktop Windows Named Pipe IPC bridge.
pub fn start_codex_desktop_ipc(on_approval: CodexApprovalCallback) {
    tokio::spawn(async move {
        let mut backoff = Duration::from_secs(1);
        loop {
            let started = Instant::now();
            if let Ok((pipe, server_pid)) = connect_same_user_pipe(CODEX_DESKTOP_PIPE).await {
                let _ = run_session(pipe, server_pid, Arc::clone(&on_approval)).await;
            }
            backoff = if started.elapsed() > Duration::from_secs(30) {
                Duration::from_secs(1)
            } else {
                (backoff * 2).min(Duration::from_secs(15))
            };
            tokio::time::sleep(backoff).await;
        }
    });
}

async fn connect_same_user_pipe(path: &str) -> io::Result<(NamedPipeClient, u32)> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let pipe = loop {
        match ClientOptions::new().open(path) {
            Ok(pipe) => break pipe,
            Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                if Instant::now() >= deadline {
                    return Err(io::Error::from(io::ErrorKind::TimedOut));
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            Err(err) => return Err(err),
        }
    };
    let pid = validate_server_same_user(pipe.as_raw_handle())?;
    Ok((pipe, pid))
}

fn validate_server_same_user(pipe: HANDLE) -> io::Result<u32> {
    let mut pid = 0u32;
    if unsafe { GetNamedPipeServerProcessId(pipe, &mut pid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if proc_handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    let proc_handle = unsafe { OwnedHandle::from_raw_handle(proc_handle) };
    let server_buf = query_token_user(proc_handle.as_raw_handle())?;
    let current_buf = query_token_user(unsafe { GetCurrentProcess() })?;
    let server = unsafe { &*server_buf.as_ptr().cast::<TOKEN_USER>() };
    let current = unsafe { &*current_buf.as_ptr().cast::<TOKEN_USER>() };
    if unsafe { EqualSid(server.User.Sid, current.User.Sid) } == 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "foreign pipe server"));
    }
    Ok(pid)
}

fn query_token_user(process: HANDLE) -> io::Result<Vec<usize>> {
    let mut token = std::ptr::null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut len = 0u32;
    unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, std::ptr::null_mut(), 0, &mut len) };
    if (len as usize) < std::mem::size_of::<TOKEN_USER>() {
        return Err(io::Error::last_os_error());
    }
    let mut buf = vec![0usize; (len as usize).div_ceil(std::mem::size_of::<usize>())];
    let ok = unsafe {
        GetTokenInformation(token.as_raw_handle(), TokenUser, buf.as_mut_ptr().cast(), len, &mut len)
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(buf)
}

async fn run_session(
    mut pipe: NamedPipeClient,
    server_pid: u32,
    on_approval: CodexApprovalCallback,
) -> io::Result<()> {
    let init_id = Uuid::new_v4().to_string();
    write_frame(
        &mut pipe,
        &json!({
            "type": "request", "requestId": init_id, "sourceClientId": "initializing-client",
            "version": 0, "method": "initialize", "timeoutMs": 5000,
            "params": { "clientType": "agent-hud" }
        }),
    )
    .await?;

    let client_id = loop {
        let msg = tokio::time::timeout(Duration::from_secs(5), read_frame(&mut pipe))
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
        if let Some(decline) = build_discovery_decline(&msg) {
            write_frame(&mut pipe, &decline).await?;
            continue;
        }
        if msg["type"] == "response" && msg["requestId"] == init_id {
            let cid = msg["result"]["clientId"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing clientId"))?;
            break cid.to_owned();
        }
    };

    let (reply_tx, mut reply_rx) = mpsc::channel::<(String, Option<Value>)>(32);
    let mut in_flight: HashSet<String> = HashSet::new();
    let mut known_owners: HashMap<String, String> = HashMap::new();

    loop {
        tokio::select! {
            Some((key, payload)) = reply_rx.recv() => {
                in_flight.remove(&key);
                if let Some(frame) = payload {
                    write_frame(&mut pipe, &frame).await?;
                }
            }
            incoming = read_frame(&mut pipe) => {
                let msg = incoming?;
                if let Some(decline) = build_discovery_decline(&msg) {
                    write_frame(&mut pipe, &decline).await?;
                    continue;
                }
                for item in extract_pending_approvals(&msg, server_pid, &mut known_owners) {
                    if !in_flight.insert(item.dedup_key.clone()) {
                        continue;
                    }
                    let rx = (on_approval)(item.approval.clone());
                    let (tx, cid) = (reply_tx.clone(), client_id.clone());
                    tokio::spawn(async move {
                        let decision = rx.await.unwrap_or(ApprovalDecision::Fallback);
                        let _ = tx.send((item.dedup_key.clone(), build_decision_frame(&cid, &item, &decision))).await;
                    });
                }
            }
        }
    }
}

fn encode_frame(value: &Value) -> io::Result<Vec<u8>> {
    let payload = serde_json::to_vec(value).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if payload.is_empty() || payload.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame size out of bounds"));
    }
    let mut buf = Vec::with_capacity(4 + payload.len());
    buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    buf.extend_from_slice(&payload);
    Ok(buf)
}

async fn write_frame(pipe: &mut NamedPipeClient, value: &Value) -> io::Result<()> {
    pipe.write_all(&encode_frame(value)?).await
}

async fn read_frame(pipe: &mut NamedPipeClient) -> io::Result<Value> {
    let mut header = [0u8; 4];
    pipe.read_exact(&mut header).await?;
    let len = u32::from_le_bytes(header) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid frame length"));
    }
    let mut payload = vec![0u8; len];
    pipe.read_exact(&mut payload).await?;
    let val: Value = serde_json::from_slice(&payload).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    val.is_object()
        .then_some(val)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "expected JSON object"))
}

fn build_discovery_decline(msg: &Value) -> Option<Value> {
    if msg["type"] != "client-discovery-request" {
        return None;
    }
    let id = msg["requestId"].as_str()?;
    Some(json!({ "type": "client-discovery-response", "requestId": id, "response": { "canHandle": false } }))
}

fn extract_pending_approvals(
    msg: &Value,
    server_pid: u32,
    known_owners: &mut HashMap<String, String>,
) -> Vec<PendingReply> {
    if msg["type"] != "broadcast" || msg["method"] != "thread-stream-state-changed" {
        return Vec::new();
    }
    let params = &msg["params"];
    let Some(thread_id) = params["conversationId"].as_str().filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    let owner_id = msg["sourceClientId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| known_owners.get(thread_id).cloned())
        .unwrap_or_default();
    if !owner_id.is_empty() {
        known_owners.insert(thread_id.to_owned(), owner_id.clone());
    }
    let state = &params["change"]["conversationState"];
    let cwd = state["cwd"].as_str().map(str::to_owned);
    let mut out = Vec::new();
    for wire in state["requests"].as_array().into_iter().flatten() {
        if wire["method"] != "mcpServer/elicitation/request" || wire["completed"] == true || wire["id"].is_null() {
            continue;
        }
        let meta = &wire["params"]["_meta"];
        let tool = meta["tool_name"].as_str().or_else(|| meta["connector_id"].as_str()).unwrap_or("mcp_tool_call").to_owned();
        let summary = wire["params"]["message"]
            .as_str()
            .or_else(|| meta["subtitle"].as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Allow Codex Desktop tool `{tool}`?"));
        out.push(PendingReply {
            dedup_key: format!("elicit:{thread_id}:{}", wire["id"]),
            thread_id: thread_id.to_owned(),
            owner_id: owner_id.clone(),
            request_id: wire["id"].clone(),
            scopes: parse_scopes(&meta["persist"]),
            is_elicitation: true,
            approval: CodexNativeApproval {
                session_id: thread_id.to_owned(),
                cwd: cwd.clone(),
                pid: Some(server_pid),
                title_hint: Some("Codex Desktop".to_string()),
                tool_name: tool,
                summary,
                raw_args: wire["params"].clone(),
                timeout_secs: Some(60),
            },
        });
    }
    out
}

fn parse_scopes(val: &Value) -> Vec<String> {
    match val {
        Value::String(s) => vec![s.clone()],
        Value::Array(arr) => arr.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

fn build_decision_frame(client_id: &str, item: &PendingReply, decision: &ApprovalDecision) -> Option<Value> {
    if !item.is_elicitation || item.owner_id.is_empty() {
        return None;
    }
    let response = match decision {
        ApprovalDecision::AllowOnce => json!({ "action": "accept", "content": {}, "_meta": null }),
        ApprovalDecision::AlwaysAllowSession => {
            let persist = if item.scopes.iter().any(|s| s == "session") {
                json!({ "persist": "session" })
            } else {
                Value::Null
            };
            json!({ "action": "accept", "content": {}, "_meta": persist })
        }
        ApprovalDecision::Deny { .. } => json!({ "action": "decline", "content": null, "_meta": null }),
        ApprovalDecision::Fallback => return None,
    };
    Some(json!({
        "type": "request", "requestId": Uuid::new_v4().to_string(),
        "sourceClientId": client_id, "targetClientId": item.owner_id,
        "version": 1, "method": ELICITATION_REPLY_METHOD, "timeoutMs": 5000,
        "params": { "conversationId": item.thread_id, "requestId": item.request_id, "response": response }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_length_prefixed_frame_and_declines_discovery() {
        let msg = json!({ "type": "client-discovery-request", "requestId": "req-9" });
        let decline = build_discovery_decline(&msg).unwrap();
        assert_eq!(decline["type"], "client-discovery-response");
        assert_eq!(decline["response"]["canHandle"], false);
        let frame = encode_frame(&decline).unwrap();
        let len = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]) as usize;
        assert_eq!(len, frame.len() - 4);
    }

    #[test]
    fn parses_elicitation_snapshot_and_maps_decisions() {
        let mut owners = HashMap::new();
        let snapshot = json!({
            "type": "broadcast",
            "method": "thread-stream-state-changed",
            "sourceClientId": "owner-1",
            "params": {
                "conversationId": "conv-77",
                "change": {
                    "type": "snapshot",
                    "conversationState": {
                        "cwd": "E:/proj",
                        "requests": [{
                            "id": 42,
                            "method": "mcpServer/elicitation/request",
                            "completed": false,
                            "params": {
                                "message": "Allow access to example.com?",
                                "_meta": {
                                    "connector_id": "browser-use",
                                    "tool_name": "access_browser_origin",
                                    "persist": ["session", "always"]
                                }
                            }
                        }]
                    }
                }
            }
        });
        let items = extract_pending_approvals(&snapshot, 999, &mut owners);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].approval.tool_name, "access_browser_origin");
        let allow = build_decision_frame("hud-1", &items[0], &ApprovalDecision::AlwaysAllowSession).unwrap();
        assert_eq!(allow["params"]["response"]["action"], "accept");
        assert_eq!(allow["params"]["response"]["_meta"]["persist"], "session");
        let deny = build_decision_frame("hud-1", &items[0], &ApprovalDecision::Deny { reason: None }).unwrap();
        assert_eq!(deny["params"]["response"]["action"], "decline");
        assert!(build_decision_frame("hud-1", &items[0], &ApprovalDecision::Fallback).is_none());
    }
}
