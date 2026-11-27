use super::{build_discovery_decline, connect_same_user_pipe, read_frame, thread_state, validate_server_same_user, write_frame, CODEX_DESKTOP_PIPE};
use serde_json::{json, Value};
use std::{os::windows::io::AsRawHandle, time::Duration};
use tokio::net::windows::named_pipe::NamedPipeClient;
use uuid::Uuid;

const TIMEOUT: Duration = Duration::from_secs(7);

pub enum SteerError {
    Failed(String),
    Uncertain,
}

pub fn codex_owner_available() -> bool {
    std::fs::OpenOptions::new().read(true).write(true).open(CODEX_DESKTOP_PIPE)
        .is_ok_and(|pipe| validate_server_same_user(pipe.as_raw_handle()).is_ok())
}

pub async fn steer_codex_turn(thread: &str, message_id: &str, text: &str) -> Result<String, SteerError> {
    if Uuid::parse_str(thread).is_err() {
        return Err(SteerError::Failed("The Codex thread id is invalid.".into()));
    }
    let (mut pipe, client, owner, turn) = tokio::time::timeout(TIMEOUT, find_active_owner(thread)).await
        .map_err(|_| SteerError::Failed("Codex Desktop did not identify its active turn.".into()))?
        .map_err(SteerError::Failed)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let payload = json!({
        "conversationId":thread,"clientUserMessageId":message_id,
        "input":[{"type":"text","text":text,"text_elements":[]}],"attachments":[],
        "restoreMessage":{"id":message_id,"text":text,"createdAt":now,
            "context":{"prompt":text,"addedFiles":[],"fileAttachments":[],"ideContext":null,"imageAttachments":[],"commentAttachments":[]}}
    });
    let response = tokio::time::timeout(TIMEOUT, request(&mut pipe, "thread-follower-steer-turn", 1, &client, Some(&owner), payload)).await;
    let Ok(Ok(response)) = response else { return Err(SteerError::Uncertain); };
    if response["resultType"] == "error" {
        let reason = response["error"].as_str().unwrap_or("request-timeout");
        if matches!(reason, "request-timeout" | "server-closed" | "client-disconnected") {
            return Err(SteerError::Uncertain);
        }
        return Err(SteerError::Failed(reason.chars().take(300).collect()));
    }
    if response["handledByClientId"] == owner && response["result"]["result"]["turnId"] == turn {
        Ok(turn)
    } else {
        Err(SteerError::Uncertain)
    }
}

async fn find_active_owner(thread: &str) -> Result<(NamedPipeClient, String, String, String), String> {
    let (mut pipe, _) = connect_same_user_pipe(CODEX_DESKTOP_PIPE).await
        .map_err(|_| "No active Codex Desktop owner is available. Use queued delivery.".to_owned())?;
    let client = request(&mut pipe, "initialize", 0, "initializing-client", None, json!({"clientType":"agent-hud"})).await?
        ["result"]["clientId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned)
        .ok_or("Codex Desktop did not return a client identity.")?;
    let owner = request(&mut pipe, "thread-owner-discovery", 1, &client, None, json!({"hostId":"local","conversationId":thread})).await?
        ["handledByClientId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned)
        .ok_or("Codex Desktop does not own this thread. Use queued delivery.")?;
    let following = |value| json!({"type":"broadcast","method":"thread-stream-following-changed","version":1,
        "sourceClientId":client,"targetClientIds":[owner],"params":{"hostId":"local","conversationId":thread,"following":value}});
    write_frame(&mut pipe, &following(true)).await.map_err(|e| e.to_string())?;
    let turn = loop {
        let message = receive(&mut pipe).await?;
        let params = &message["params"];
        if message["type"] != "broadcast" || message["method"] != "thread-stream-state-changed" ||
            message["sourceClientId"] != owner || params["hostId"] != "local" || params["conversationId"] != thread ||
            params["change"]["type"] != "snapshot" { continue; }
        if !matches!(message["version"].as_i64(), Some(11 | 13)) {
            return Err("Codex Desktop uses an unsupported thread-state version.".into());
        }
        break active_turn(&params["change"]["conversationState"])
            .ok_or("Codex Desktop did not report a running turn eligible for steering.")?.to_owned();
    };
    let _ = write_frame(&mut pipe, &following(false)).await;
    Ok((pipe, client, owner, turn))
}

fn active_turn(state: &Value) -> Option<&str> {
    let turns = thread_state::turns(state)?;
    let turn = turns.last()?;
    (turn["status"] == "inProgress" && !has_pending_input(state, turn))
        .then(|| turn["turnId"].as_str().or_else(|| turn["id"].as_str())).flatten()
}

fn has_pending_input(state: &Value, turn: &Value) -> bool {
    [&state["requests"], &turn["requests"]].into_iter().any(|requests|
        requests.as_array().is_some_and(|rows| !rows.is_empty()) ||
        requests.as_object().is_some_and(|rows| !rows.is_empty()))
}

async fn request(pipe: &mut NamedPipeClient, method: &str, version: u8, source: &str, target: Option<&str>, params: Value) -> Result<Value, String> {
    let id = Uuid::new_v4().to_string();
    let mut payload = json!({"type":"request","requestId":id,"sourceClientId":source,"version":version,"method":method,
        "timeoutMs":TIMEOUT.as_millis() as u64,"params":params});
    if let Some(target) = target { payload["targetClientId"] = target.into(); }
    write_frame(pipe, &payload).await.map_err(|error| error.to_string())?;
    loop {
        let response = receive(pipe).await?;
        if response["type"] == "response" && response["requestId"] == id { return Ok(response); }
    }
}

async fn receive(pipe: &mut NamedPipeClient) -> Result<Value, String> {
    loop {
        let message = read_frame(pipe).await.map_err(|error| error.to_string())?;
        if let Some(decline) = build_discovery_decline(&message) {
            write_frame(pipe, &decline).await.map_err(|error| error.to_string())?;
        } else {
            return Ok(message);
        }
    }
}
