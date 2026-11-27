use hud_core::{
    AgentKind, ApprovalDecision, IpcRequest, IpcResponse, SessionSource, DEFAULT_APPROVAL_TIMEOUT_SECS,
};
use hud_platform_win::{
    ipc::{default_ipc_pipe_name, send_ipc_request},
    jump_back::get_parent_pid,
};
use serde_json::{json, Value};
use std::io::Read;
use std::str::FromStr;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HookMode {
    Observe,
    Approve,
}

#[derive(Debug, Clone)]
struct CliArgs {
    agent: AgentKind,
    event_override: Option<String>,
    mode: HookMode,
    timeout_secs: u64,
    pipe_name: String,
}

fn parse_args<I: IntoIterator<Item = String>>(iter: I) -> Result<CliArgs, String> {
    let mut agent: Option<AgentKind> = None;
    let mut event_override = None;
    let mut mode = HookMode::Observe;
    let mut timeout_secs = DEFAULT_APPROVAL_TIMEOUT_SECS;
    let mut pipe_name = default_ipc_pipe_name();

    let mut it = iter.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--agent" => {
                let val = it.next().ok_or("--agent requires value")?;
                agent = Some(AgentKind::from_str(&val)?);
            }
            "--event" => {
                event_override = Some(it.next().ok_or("--event requires value")?);
            }
            "--mode" => {
                let val = it.next().ok_or("--mode requires value")?;
                mode = match val.to_ascii_lowercase().as_str() {
                    "approve" => HookMode::Approve,
                    _ => HookMode::Observe,
                };
            }
            "--timeout-secs" => {
                let val = it.next().ok_or("--timeout-secs requires value")?;
                timeout_secs = val.parse::<u64>().unwrap_or(DEFAULT_APPROVAL_TIMEOUT_SECS);
            }
            "--pipe" => {
                pipe_name = it.next().ok_or("--pipe requires value")?;
            }
            _ => {}
        }
    }

    Ok(CliArgs {
        agent: agent.unwrap_or(AgentKind::Codex),
        event_override,
        mode,
        timeout_secs: timeout_secs.clamp(5, 300),
        pipe_name,
    })
}

struct NormalizedHook {
    session_id: String,
    event_name: String,
    cwd: Option<String>,
    tool_name: Option<String>,
    summary: Option<String>,
    raw_args: Value,
}

fn normalize_payload(agent: AgentKind, event_override: Option<&str>, raw: &Value) -> NormalizedHook {
    match agent {
        AgentKind::Antigravity => {
            let session_id = str_at(raw, &["conversationId"])
                .unwrap_or_else(|| "antigravity-default".to_string());
            let event_name = event_override
                .map(str::to_string)
                .or_else(|| str_at(raw, &["hookEventName"]))
                .unwrap_or_else(|| "PreToolUse".to_string());
            let cwd = str_at(raw, &["cwd"]).or_else(|| {
                raw.get("workspacePaths")
                    .and_then(|v| v.as_array())
                    .and_then(|arr| arr.first())
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            });
            let tool_name = raw
                .get("toolCall")
                .and_then(|tc| tc.get("name"))
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let raw_args = raw
                .get("toolCall")
                .and_then(|tc| tc.get("args"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            let summary = summarize_args(tool_name.as_deref(), &raw_args, raw.get("lastUserInput"));
            NormalizedHook {
                session_id,
                event_name,
                cwd,
                tool_name,
                summary,
                raw_args,
            }
        }
        AgentKind::Cursor => {
            let session_id = str_at(raw, &["conversation_id"])
                .or_else(|| str_at(raw, &["session_id"]))
                .unwrap_or_else(|| "cursor-default".to_string());
            let event_name = event_override
                .map(str::to_string)
                .or_else(|| str_at(raw, &["hook_event_name"]))
                .unwrap_or_else(|| "PreToolUse".to_string());
            let cwd = str_at(raw, &["cwd"]).or_else(|| {
                raw.get("workspace_roots")
                    .and_then(|v| v.as_array())
                    .and_then(|arr| arr.first())
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            });
            let tool_name = str_at(raw, &["tool_name"])
                .or_else(|| raw.get("command").map(|_| "Shell".to_string()));
            let raw_args = raw
                .get("tool_input")
                .cloned()
                .unwrap_or_else(|| match raw.get("command") {
                    Some(cmd) => json!({ "command": cmd }),
                    None => json!({}),
                });
            let summary = summarize_args(tool_name.as_deref(), &raw_args, raw.get("command"));
            NormalizedHook {
                session_id,
                event_name,
                cwd,
                tool_name,
                summary,
                raw_args,
            }
        }
        _ => {
            let session_id = str_at(raw, &["session_id"])
                .or_else(|| str_at(raw, &["sessionId"]))
                .unwrap_or_else(|| format!("{}-default", agent.cli_arg()));
            let event_name = event_override
                .map(str::to_string)
                .or_else(|| str_at(raw, &["hook_event_name"]))
                .or_else(|| str_at(raw, &["hookEventName"]))
                .unwrap_or_else(|| "PreToolUse".to_string());
            let cwd = str_at(raw, &["cwd"]);
            let tool_name = str_at(raw, &["tool_name"]).or_else(|| str_at(raw, &["toolName"]));
            let raw_args = raw
                .get("tool_input")
                .or_else(|| raw.get("toolInput"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            let summary = summarize_args(tool_name.as_deref(), &raw_args, raw.get("prompt"));
            NormalizedHook {
                session_id,
                event_name,
                cwd,
                tool_name,
                summary,
                raw_args,
            }
        }
    }
}

fn str_at(val: &Value, keys: &[&str]) -> Option<String> {
    let mut cur = val;
    for k in keys {
        cur = cur.get(*k)?;
    }
    cur.as_str().map(str::to_string)
}

fn summarize_args(
    tool_name: Option<&str>,
    raw_args: &Value,
    fallback_input: Option<&Value>,
) -> Option<String> {
    for key in [
        "CommandLine",
        "command",
        "cmd",
        "Path",
        "TargetFile",
        "file_path",
        "path",
        "query",
        "Url",
    ] {
        if let Some(s) = raw_args.get(key).and_then(|v| v.as_str()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(truncate_chars(trimmed, 160));
            }
        }
    }
    if let Some(obj) = raw_args.as_object() {
        if !obj.is_empty() {
            return Some(truncate_chars(&raw_args.to_string(), 160));
        }
    }
    if let Some(s) = fallback_input.and_then(|v| v.as_str()) {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Some(truncate_chars(trimmed, 120));
        }
    }
    tool_name.map(|t| format!("执行 {t}"))
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out: String = s.chars().take(max_chars).collect();
    if s.chars().count() > max_chars {
        out.push_str("...");
    }
    out
}

fn format_stdout_for_agent(
    agent: AgentKind,
    event_name: &str,
    decision: Option<&ApprovalDecision>,
) -> Option<String> {
    match agent {
        AgentKind::Antigravity => match event_name {
            "PreToolUse" => {
                let val = match decision {
                    Some(ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllowSession) => {
                        json!({"decision": "allow"})
                    }
                    Some(ApprovalDecision::Deny { reason }) => json!({
                        "decision": "deny",
                        "reason": reason.clone().unwrap_or_else(|| "在 Agent HUD 中被拒绝".to_string())
                    }),
                    Some(ApprovalDecision::Fallback) | None => json!({"decision": "ask"}),
                };
                Some(val.to_string())
            }
            "Stop" => Some(json!({"decision": ""}).to_string()),
            _ => Some("{}".to_string()),
        },
        AgentKind::Codex => match event_name {
            "PermissionRequest" => match decision {
                Some(ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllowSession) => {
                    Some(json!({"decision": "allow"}).to_string())
                }
                Some(ApprovalDecision::Deny { reason }) => Some(
                    json!({
                        "decision": "deny",
                        "reason": reason.clone().unwrap_or_else(|| "在 Agent HUD 中被拒绝".to_string())
                    })
                    .to_string(),
                ),
                Some(ApprovalDecision::Fallback) | None => None,
            },
            "PreToolUse" => match decision {
                Some(ApprovalDecision::Deny { reason }) => Some(
                    json!({
                        "decision": "deny",
                        "reason": reason.clone().unwrap_or_else(|| "在 Agent HUD 中被拒绝".to_string())
                    })
                    .to_string(),
                ),
                _ => None,
            },
            _ => None,
        },
        AgentKind::WorkBuddy => match event_name {
            "PreToolUse" | "PermissionRequest" => {
                let val = match decision {
                    Some(ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllowSession) => {
                        json!({"permissionDecision": "allow"})
                    }
                    Some(ApprovalDecision::Deny { reason }) => json!({
                        "permissionDecision": "deny",
                        "additionalContext": reason.clone().unwrap_or_else(|| "在 Agent HUD 中被拒绝".to_string())
                    }),
                    Some(ApprovalDecision::Fallback) | None => {
                        json!({"permissionDecision": "ask"})
                    }
                };
                Some(val.to_string())
            }
            _ => None,
        },
        AgentKind::ClaudeCode | AgentKind::CodeBuddy | AgentKind::Qoder | AgentKind::QoderCn
        | AgentKind::QoderWork | AgentKind::Qwen | AgentKind::ZCode => match event_name {
            "PreToolUse" | "PermissionRequest" => {
                let perm = match decision {
                    Some(ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllowSession) => "allow",
                    Some(ApprovalDecision::Deny { .. }) => "deny",
                    Some(ApprovalDecision::Fallback) | None => "ask",
                };
                Some(json!({"hookSpecificOutput": {"hookEventName": event_name, "permissionDecision": perm}}).to_string())
            }
            _ => None,
        },
        AgentKind::Cursor => match event_name {
            "PreToolUse" | "PermissionRequest" | "beforeShellExecution" => {
                let val = match decision {
                    Some(ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllowSession) => json!({"permission": "allow"}),
                    Some(ApprovalDecision::Deny { reason }) => json!({"permission": "deny", "user_message": reason.clone().unwrap_or_else(|| "在 Agent HUD 中被拒绝".into())}),
                    Some(ApprovalDecision::Fallback) | None => json!({"permission": "ask"}),
                };
                Some(val.to_string())
            }
            _ => None,
        },
        AgentKind::Copilot => match event_name {
            "PreToolUse" | "PermissionRequest" | "permissionRequest" => match decision {
                Some(ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllowSession) => Some(json!({"behavior": "allow"}).to_string()),
                Some(ApprovalDecision::Deny { .. }) => Some(json!({"behavior": "deny"}).to_string()),
                Some(ApprovalDecision::Fallback) | None => None,
            },
            _ => None,
        },
        _ => match event_name {
            "PreToolUse" | "PermissionRequest" | "BeforeTool" => {
                let val = match decision {
                    Some(ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllowSession) => json!({"decision": "allow"}),
                    Some(ApprovalDecision::Deny { reason }) => json!({"decision": "deny", "reason": reason.clone().unwrap_or_else(|| "在 Agent HUD 中被拒绝".into())}),
                    Some(ApprovalDecision::Fallback) | None => json!({"decision": "ask"}),
                };
                Some(val.to_string())
            }
            _ => None,
        },
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(_) => return,
    };

    let mut stdin_buf = String::new();
    let _ = std::io::stdin().read_to_string(&mut stdin_buf);
    let raw_val: Value = if stdin_buf.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(&stdin_buf).unwrap_or_else(|_| json!({}))
    };

    let norm = normalize_payload(args.agent, args.event_override.as_deref(), &raw_val);
    let ppid = get_parent_pid(std::process::id());
    let is_approval_event = args.mode == HookMode::Approve
        && matches!(
            norm.event_name.as_str(),
            "PreToolUse" | "PermissionRequest" | "BeforeTool" | "beforeShellExecution"
        );

    let decision = if is_approval_event {
        let req = IpcRequest::RequestApproval {
            agent: args.agent,
            session_id: norm.session_id,
            cwd: norm.cwd,
            pid: ppid,
            title_hint: None,
            tool_name: norm.tool_name.unwrap_or_else(|| "Tool".to_string()),
            summary: norm.summary.unwrap_or_else(|| "等待审批".to_string()),
            raw_args: norm.raw_args,
            timeout_secs: Some(args.timeout_secs),
        };
        match send_ipc_request(
            &args.pipe_name,
            &req,
            Duration::from_millis(250),
            Duration::from_secs(args.timeout_secs + 3),
        )
        .await
        {
            Ok(IpcResponse::ApprovalResult { decision }) => Some(decision),
            _ => Some(ApprovalDecision::Fallback),
        }
    } else {
        let req = IpcRequest::LifecycleEvent {
            agent: args.agent,
            session_id: norm.session_id,
            event_name: norm.event_name.clone(),
            cwd: norm.cwd,
            pid: ppid,
            title_hint: None,
            tool_name: norm.tool_name,
            summary: norm.summary,
            status_hint: None,
            source: Some(SessionSource::Hook),
        };
        let _ = send_ipc_request(
            &args.pipe_name,
            &req,
            Duration::from_millis(150),
            Duration::from_millis(250),
        )
        .await;
        None
    };

    if let Some(out) = format_stdout_for_agent(args.agent, &norm.event_name, decision.as_ref()) {
        println!("{out}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_antigravity_and_cursor_payloads() {
        let payload = json!({
            "conversationId": "conv-123",
            "hookEventName": "PreToolUse",
            "cwd": "E:\\repo\\app",
            "toolCall": {
                "name": "run_command",
                "args": { "CommandLine": "cargo test" }
            }
        });
        let norm = normalize_payload(AgentKind::Antigravity, None, &payload);
        assert_eq!(norm.session_id, "conv-123");
        assert_eq!(norm.event_name, "PreToolUse");
        assert_eq!(norm.tool_name.as_deref(), Some("run_command"));
        assert_eq!(norm.summary.as_deref(), Some("cargo test"));

        let cursor_payload = json!({
            "conversation_id": "cur-1",
            "workspace_roots": ["E:\\repo\\cur"],
            "command": "npm test"
        });
        let c_norm = normalize_payload(AgentKind::Cursor, Some("PreToolUse"), &cursor_payload);
        assert_eq!(c_norm.session_id, "cur-1");
        assert_eq!(c_norm.cwd.as_deref(), Some("E:\\repo\\cur"));
        assert_eq!(c_norm.summary.as_deref(), Some("npm test"));
    }

    #[test]
    fn format_outputs_for_all_7_agents_fail_open() {
        assert_eq!(
            format_stdout_for_agent(
                AgentKind::Antigravity,
                "PreToolUse",
                Some(&ApprovalDecision::Fallback)
            )
            .as_deref(),
            Some(r#"{"decision":"ask"}"#)
        );
        assert_eq!(
            format_stdout_for_agent(
                AgentKind::Codex,
                "PermissionRequest",
                Some(&ApprovalDecision::AllowOnce)
            )
            .as_deref(),
            Some(r#"{"decision":"allow"}"#)
        );
        assert_eq!(
            format_stdout_for_agent(
                AgentKind::WorkBuddy,
                "PreToolUse",
                Some(&ApprovalDecision::Fallback)
            )
            .as_deref(),
            Some(r#"{"permissionDecision":"ask"}"#)
        );
        assert!(format_stdout_for_agent(
            AgentKind::ClaudeCode,
            "PermissionRequest",
            Some(&ApprovalDecision::Fallback)
        )
        .unwrap()
        .contains(r#""permissionDecision":"ask""#));
        assert_eq!(
            format_stdout_for_agent(
                AgentKind::Cursor,
                "PreToolUse",
                Some(&ApprovalDecision::Fallback)
            )
            .as_deref(),
            Some(r#"{"permission":"ask"}"#)
        );
        assert_eq!(
            format_stdout_for_agent(
                AgentKind::GeminiCli,
                "PreToolUse",
                Some(&ApprovalDecision::Fallback)
            )
            .as_deref(),
            Some(r#"{"decision":"ask"}"#)
        );
        assert_eq!(
            format_stdout_for_agent(
                AgentKind::OpenCode,
                "PreToolUse",
                Some(&ApprovalDecision::Fallback)
            )
            .as_deref(),
            Some(r#"{"decision":"ask"}"#)
        );
    }
}
