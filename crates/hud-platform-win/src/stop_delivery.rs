use hud_core::AgentKind;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Deserialize, Serialize)]
pub struct StopEvent {
    pub agent: AgentKind,
    pub session: String,
    pub loop_count: Option<u64>,
    pub stop_hook_active: Option<bool>,
}

#[derive(Deserialize)]
pub struct Continuation {
    pub id: String,
    pub text: String,
}

pub fn stop_limit(agent: AgentKind) -> Option<u64> {
    use AgentKind::*;
    Some(match agent {
        Cursor | Trae | TraeCn => 4,
        ZCode | Qoder | QoderCn | QoderWork => 3,
        WorkBuddy | CodeBuddy | CodeBuddyCn => 4,
        Kimi => 1,
        GeminiCli | Qwen | Copilot | Droid | Devin | Goose => 3,
        _ => return None,
    })
}

pub fn stop_output(agent: AgentKind, prompt: &str) -> Option<Value> {
    use AgentKind::*;
    Some(match agent {
        Cursor => json!({"followup_message":prompt}),
        Trae | TraeCn | ZCode | WorkBuddy | CodeBuddy | CodeBuddyCn => json!({"decision":"block","reason":prompt}),
        Qoder | QoderCn | QoderWork | GeminiCli => json!({"decision":"deny","reason":prompt}),
        Qwen | Copilot | Droid | Devin | Goose => json!({"decision":"block","reason":prompt}),
        Kimi => json!({"hookSpecificOutput":{"permissionDecision":"deny","permissionDecisionReason":prompt}}),
        _ => return None,
    })
}

pub fn mcp_pipe_name() -> Result<String, String> {
    super::ipc::pipe_name_for(&super::ipc::default_data_dir(), "mcp")
}

pub async fn request_continuation(event: &StopEvent) -> Option<Continuation> {
    let response = request(json!({"method":"claim_stop","event":event})).await?;
    serde_json::from_value(response).ok()
}

pub async fn continuation_written(event: &StopEvent, id: &str) {
    let _ = request(json!({"method":"acknowledge_stop","event":event,"id":id})).await;
}

async fn request(payload: Value) -> Option<Value> {
    super::ipc::send_json_pipe_request::<_, Result<Value, String>>(
        &mcp_pipe_name().ok()?, &payload, 4096, 256 * 1024,
        Duration::from_millis(100), Duration::from_millis(350), true,
    ).await.ok()?.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route1_stop_hooks_expose_limits_and_stdout_json() {
        for agent in [
            AgentKind::GeminiCli, AgentKind::Qwen, AgentKind::Copilot,
            AgentKind::Droid, AgentKind::Devin, AgentKind::Goose,
            AgentKind::CodeBuddyCn, AgentKind::Kimi,
        ] {
            assert!(stop_limit(agent).is_some(), "{agent:?} missing stop_limit");
            assert!(stop_output(agent, "next prompt").is_some(), "{agent:?} missing stop_output");
        }
        assert_eq!(stop_output(AgentKind::GeminiCli, "hi").unwrap()["decision"], "deny");
        assert_eq!(stop_output(AgentKind::Copilot, "hi").unwrap()["decision"], "block");
    }
}
