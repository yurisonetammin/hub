use hud_core::{AgentKind, ApprovalDecision};
use serde_json::{json, Map, Value};

pub(super) fn format_stdout_for_agent(
    agent: AgentKind,
    event_name: &str,
    decision: Option<&ApprovalDecision>,
    input: &Value,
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
                    _ => json!({"decision": "ask"}),
                };
                Some(val.to_string())
            }
            "Stop" => Some(json!({"decision": ""}).to_string()),
            _ => Some("{}".to_string()),
        },
        AgentKind::Codex | AgentKind::ClaudeCode | AgentKind::ZCode
            if event_name == "PermissionRequest" =>
        {
            permission_response(decision?, input).map(|response| {
                json!({"hookSpecificOutput": {
                    "hookEventName":"PermissionRequest",
                    "decision":response,
                }})
                .to_string()
            })
        }
        AgentKind::Codex | AgentKind::ClaudeCode => None,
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
                    _ => {
                        json!({"permissionDecision": "ask"})
                    }
                };
                Some(val.to_string())
            }
            _ => None,
        },
        AgentKind::CodeBuddy
        | AgentKind::CodeBuddyCn
        | AgentKind::Qoder
        | AgentKind::QoderCn
        | AgentKind::QoderWork
        | AgentKind::Qwen
        | AgentKind::ZCode => match event_name {
            "PreToolUse" | "PermissionRequest" => {
                let perm = match decision {
                    Some(ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllowSession) => {
                        "allow"
                    }
                    Some(ApprovalDecision::Deny { .. }) => "deny",
                    _ => "ask",
                };
                Some(json!({"hookSpecificOutput": {"hookEventName": event_name, "permissionDecision": perm}}).to_string())
            }
            _ => None,
        },
        AgentKind::Cursor => match event_name {
            "PreToolUse" | "PermissionRequest" | "beforeShellExecution" => {
                let val = match decision {
                    Some(ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllowSession) => {
                        json!({"permission": "allow"})
                    }
                    Some(ApprovalDecision::Deny { reason }) => {
                        json!({"permission": "deny", "user_message": reason.clone().unwrap_or_else(|| "在 Agent HUD 中被拒绝".into())})
                    }
                    _ => json!({"permission": "ask"}),
                };
                Some(val.to_string())
            }
            _ => None,
        },
        AgentKind::Copilot => match event_name {
            "PreToolUse" | "PermissionRequest" | "permissionRequest" => match decision {
                Some(ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllowSession) => {
                    Some(json!({"behavior": "allow"}).to_string())
                }
                Some(ApprovalDecision::Deny { .. }) => {
                    Some(json!({"behavior": "deny"}).to_string())
                }
                _ => None,
            },
            _ => None,
        },
        _ => match event_name {
            "PreToolUse" | "PermissionRequest" | "BeforeTool" => {
                let val = match decision {
                    Some(ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllowSession) => {
                        json!({"decision": "allow"})
                    }
                    Some(ApprovalDecision::Deny { reason }) => {
                        json!({"decision": "deny", "reason": reason.clone().unwrap_or_else(|| "在 Agent HUD 中被拒绝".into())})
                    }
                    _ => json!({"decision": "ask"}),
                };
                Some(val.to_string())
            }
            _ => None,
        },
    }
}

fn permission_response(decision: &ApprovalDecision, input: &Value) -> Option<Value> {
    let response = match decision {
        ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllowSession => {
            json!({"behavior":"allow"})
        }
        ApprovalDecision::Deny { reason } => {
            let message = reason
                .as_deref()
                .unwrap_or("The user denied this tool call in Agent HUD.");
            json!({"behavior":"deny", "message": message})
        }
        ApprovalDecision::Answer { answers } => {
            let mut input = input.as_object()?.clone();
            let mut written = Map::new();
            for question in input.get("questions")?.as_array()? {
                let prompt = question["question"].as_str()?;
                let key = question["id"]
                    .as_str()
                    .filter(|id| !id.trim().is_empty())
                    .unwrap_or(prompt);
                if let Some(answer) = answers.get(key) {
                    written.insert(prompt.into(), json!(answer.text()));
                }
            }
            input.insert("answers".into(), Value::Object(written));
            json!({"behavior":"allow","updatedInput":input})
        }
        ApprovalDecision::ApprovePlan { accept_edits } => {
            let mut response = json!({"behavior":"allow","updatedInput":input});
            if *accept_edits {
                response["updatedPermissions"] = json!([
                    {"type":"setMode","mode":"acceptEdits","destination":"session"}
                ]);
            }
            response
        }
        ApprovalDecision::KeepPlanning { message } => {
            let feedback = message.trim();
            let reviewed = "The user reviewed this plan in Agent HUD and did not approve it.";
            let message = if feedback.is_empty() {
                format!("{reviewed} They want to keep planning.")
            } else {
                format!("{reviewed} Their feedback: {feedback}")
            };
            json!({"behavior":"deny","message":message})
        }
        ApprovalDecision::Fallback => return None,
    };
    Some(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hud_core::ApprovalAnswer;

    #[test]
    fn answer_preserves_original_input_and_leaves_out_skipped_keys() {
        let input = json!({"questions":[{"id":"a","question":"First?"},{"question":"Second?"}],"meta":"value"});
        let decision = ApprovalDecision::Answer {
            answers: [(
                "a".into(),
                ApprovalAnswer {
                    selected: vec!["One".into(), "Two".into()],
                    custom: Some("Other".into()),
                },
            )]
            .into(),
        };
        let value = permission_response(&decision, &input).unwrap();
        assert_eq!(
            value["updatedInput"]["answers"],
            json!({"First?":"One, Two, Other"})
        );
        assert_eq!(value["updatedInput"]["meta"], "value");
    }

    #[test]
    fn plan_modes_and_feedback_use_claude_permission_schema() {
        let input = json!({"plan":"Implement the requested change","allowedPrompts":[]});
        let approve = permission_response(
            &ApprovalDecision::ApprovePlan { accept_edits: true },
            &input,
        )
        .unwrap();
        assert_eq!(approve["updatedInput"], input);
        assert_eq!(approve["updatedPermissions"][0]["mode"], "acceptEdits");
        let plain = permission_response(&ApprovalDecision::ApprovePlan { accept_edits: false }, &input).unwrap();
        assert!(plain.get("updatedPermissions").is_none());
        let feedback = permission_response(
            &ApprovalDecision::KeepPlanning {
                message: "Fix error handling".into(),
            },
            &input,
        )
        .unwrap();
        assert_eq!(feedback["behavior"], "deny");
        assert!(feedback["message"]
            .as_str()
            .unwrap()
            .contains("Fix error handling"));
        let original = permission_response(
            &ApprovalDecision::KeepPlanning { message: "请保留现有接口".into() },
            &input,
        ).unwrap();
        assert!(original["message"].as_str().unwrap().contains("请保留现有接口"));
    }
}
