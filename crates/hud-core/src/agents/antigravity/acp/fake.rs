//! A simulated `agy acp` server: a real child process that speaks the line
//! protocol of the Agent Client Protocol, so that the driver's handshake,
//! queue, timeout and clean-up can be verified without a real Antigravity
//! install.
//!
//! It is **not** `agy`. Every behaviour it has was written here to exercise
//! one rule of the driver, and none of it is evidence about the real server.
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;

/// The scenarios it can be told to play, by `HUD_FAKE_AGY`.
pub const SCENARIOS: [&str; 8] = [
    "ok",
    "silent_new",
    "silent",
    "signed_out",
    "no_session",
    "busy",
    "noisy",
    "stream",
];

/// Runs the server until its input ends, then exits. Never returns.
pub fn run() -> ! {
    let scenario = std::env::var("HUD_FAKE_AGY").unwrap_or_else(|_| "ok".to_owned());
    let version = std::env::var("HUD_FAKE_AGY_VERSION").unwrap_or_else(|_| "1.5.24".to_owned());
    let log = std::env::var_os("HUD_FAKE_AGY_LOG").map(PathBuf::from);
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    let mut server_id = 1_000u64;
    let mut sessions = 0u32;
    // The `session/prompt` whose turn has not ended: its id and its session.
    let mut turn: Option<(Value, String)> = None;
    // The permission request this server is waiting for an answer to.
    let mut asking: Option<Value> = None;

    let write = |out: &mut std::io::Stdout, message: &Value| {
        let _ = writeln!(out, "{message}");
        let _ = out.flush();
    };

    for line in stdin.lock().lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let method = message["method"].as_str().unwrap_or_default().to_owned();
        if let Some(log) = log.as_ref() {
            if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
                let _ = writeln!(file, "{method}");
            }
        }
        let id = message.get("id").cloned();
        let rid = id.clone().unwrap_or(Value::Null);
        let params = message["params"].clone();
        let session = params["sessionId"].as_str().unwrap_or_default().to_owned();

        // The person's answer to a permission request ends the turn.
        if asking.is_some() && id == asking {
            asking = None;
            if let Some((turn_id, _)) = turn.take() {
                write(&mut out, &reply(&turn_id, json!({ "stopReason": "end_turn" })));
            }
            continue;
        }

        match method.as_str() {
            "initialize" => {
                write(&mut out, &reply(&rid, initialize(&version)));
                if scenario == "noisy" {
                    let _ = writeln!(out, "the agent says something that is no message");
                    let _ = out.flush();
                }
            }
            "session/new" => {
                if scenario == "signed_out" {
                    let error = json!({ "code": -32000, "message": "Authentication required" });
                    write(&mut out, &failed(&rid, error));
                    continue;
                }
                if scenario == "silent_new" {
                    continue;
                }
                sessions += 1;
                write(&mut out, &reply(&rid, json!({ "sessionId": format!("session_{sessions}") })));
            }
            "session/resume" | "session/load" => {
                if scenario == "no_session" {
                    let error = json!({ "code": -32602, "message": "Session not found" });
                    write(&mut out, &failed(&rid, error));
                    continue;
                }
                write(&mut out, &reply(&rid, json!({})));
            }
            "session/set_config_option" | "session/close" => {
                write(&mut out, &reply(&rid, json!({})));
            }
            "session/prompt" => {
                let Some(id) = id else { continue };
                if scenario == "silent" {
                    turn = Some((id, session));
                    continue;
                }
                let said = params["prompt"].as_array().and_then(|items| items.first()).and_then(|item| item["text"].as_str()).unwrap_or("working on it");
                if scenario == "stream" {
                    for (kind, text) in [
                        ("agent_message_chunk", "alpha-message"),
                        ("agent_thought_chunk", "thinking-bit"),
                        ("agent_message_chunk", "omega-message"),
                    ] {
                        write(&mut out, &chunk(&session, kind, text));
                    }
                    write(&mut out, &json!({
                        "jsonrpc": "2.0", "method": "session/update",
                        "params": { "sessionId": session, "update": { "sessionUpdate": "tool_call", "toolCallId": "tool-1", "title": "run tests" } }
                    }));
                    write(&mut out, &reply(&id, json!({ "stopReason": "end_turn" })));
                    continue;
                }
                // The turn shows itself: the agent took the prompt.
                write(&mut out, &chunk(&session, "agent_message_chunk", said));
                if scenario == "busy" {
                    server_id += 1;
                    let ask = json!({
                        "jsonrpc": "2.0",
                        "id": server_id,
                        "method": "session/request_permission",
                        "params": {
                            "sessionId": session,
                            "toolCall": {
                                "toolCallId": "35c266d8",
                                "title": "echo ran",
                                "kind": "execute",
                                "rawInput": { "CommandLine": "echo ran" },
                            },
                            "options": [
                                { "optionId": "allow-once", "name": "Allow", "kind": "allow_once" },
                                { "optionId": "deny-once", "name": "Deny", "kind": "reject_once" },
                            ],
                        },
                    });
                    write(&mut out, &ask);
                    asking = Some(json!(server_id));
                    turn = Some((id, session));
                    continue;
                }
                write(&mut out, &reply(&rid, json!({ "stopReason": "end_turn" })));
            }
            "session/cancel" => {
                if let Some((turn_id, _)) = turn.take() {
                    write(&mut out, &reply(&turn_id, json!({ "stopReason": "cancelled" })));
                }
            }
            _ => {
                if id.is_some() {
                    let error = json!({ "code": -32601, "message": "no such method" });
                    write(&mut out, &failed(&rid, error));
                }
            }
        }
    }
    let _ = out.flush();
    std::process::exit(0)
}

fn chunk(session: &str, kind: &str, text: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {
            "sessionId": session,
            "update": { "sessionUpdate": kind, "content": { "type": "text", "text": text } },
        },
    })
}

fn initialize(version: &str) -> Value {
    json!({
        "protocolVersion": 1,
        "agentCapabilities": {
            "loadSession": false,
            "promptCapabilities": { "image": false, "audio": false, "embeddedContext": false },
            "sessionCapabilities": { "resume": {}, "close": {} },
        },
        "agentInfo": { "name": "antigravity", "version": version },
        "authMethods": [{ "id": "antigravity-login", "name": "Sign in" }],
    })
}

fn reply(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn failed(id: &Value, error: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": error })
}
