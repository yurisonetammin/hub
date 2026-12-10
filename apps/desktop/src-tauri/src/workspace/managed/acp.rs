#![allow(dead_code)]
//! ACP session driver shared by the CLIs that speak the protocol.
//! Engines that cannot `session/load` start a fresh session and take a handoff.

use serde_json::{json, Value};

use super::driver::supports_load;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Initialize,
    NewSession,
    LoadSession,
    Prompt,
    Cancel,
    Permission { id: Value },
}

pub fn next_request(engine: &str, native: Option<&str>, prompt: &str, incoming: Option<&Value>) -> Step {
    let _ = prompt;
    if let Some(message) = incoming {
        if message["method"] == "session/request_permission" {
            return Step::Permission { id: message["id"].clone() };
        }
    }
    match native {
        Some(id) if supports_load(engine) && !id.is_empty() => Step::LoadSession,
        Some(_) => Step::Prompt,
        None => Step::NewSession,
    }
}

pub fn request(step: &Step, engine: &str, prompt: &str, native: Option<&str>) -> Value {
    let _ = engine;
    match step {
        Step::Initialize => json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"client":{"name":"agent-hud"}}}),
        Step::NewSession => json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":".","mcpServers":[]}}),
        Step::LoadSession => json!({"jsonrpc":"2.0","id":2,"method":"session/load","params":{"sessionId":native.unwrap_or_default()}}),
        Step::Prompt => json!({"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{"prompt":[{"type":"text","text":prompt}]}}),
        Step::Cancel => json!({"jsonrpc":"2.0","method":"session/cancel"}),
        Step::Permission { id } => json!({"jsonrpc":"2.0","id":id,"result":{"outcome":"selected","optionId":"allow"}}),
    }
}

pub fn fallback_prompt(engine: &str, summary: &str) -> Option<String> {
    (!supports_load(engine)).then(|| format!("Continue this workbench handoff.\n{summary}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pi_falls_back_to_a_new_session_and_permissions_are_forwarded() {
        assert!(matches!(next_request("pi", Some("old"), "go", None), Step::Prompt));
        assert!(fallback_prompt("pi", "summary").unwrap().contains("summary"));
        assert!(matches!(next_request("codex", Some("old"), "go", None), Step::LoadSession));
        let incoming = json!({"method":"session/request_permission","id":9});
        assert!(matches!(next_request("codex", Some("old"), "go", Some(&incoming)), Step::Permission { .. }));
        assert_eq!(request(&Step::Initialize, "codex", "go", None)["method"], "initialize");
    }
}
