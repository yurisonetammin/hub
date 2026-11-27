use super::*;
use serde_json::json;

#[tokio::test]
async fn questions_require_typed_answers_and_stay_out_of_the_allowlist() {
    let manager = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
    manager.update_config(|config| config.auto_approve_safe = true);
    let response = manager.submit_approval(
        AgentKind::ClaudeCode, "claude".into(), None, None, None, "AskUserQuestion".into(),
        "Question".into(), json!({"questions":[
            {"id":"q1","question":"Pick an option","options":[{"label":"one"},{"label":"two"}],"multiSelect":true},
            {"id":"q2","question":"Skip this","options":[{"label":"other"}]}
        ]}), None, SessionSource::Hook,
    );
    let snapshot = manager.snapshot();
    let request = &snapshot.approvals[0];
    assert_eq!(snapshot.sessions[0].status, SessionStatus::WaitingInput);
    assert!(manager.resolve_top_approval_via_hotkey(true).is_err());
    assert!(!manager.resolve_approval(&request.id, ApprovalDecision::AllowOnce));
    let invalid = ApprovalDecision::Answer {
        answers: [(
            "q1".into(),
            ApprovalAnswer {
                selected: vec!["invented".into()],
                custom: None,
            },
        )]
        .into(),
    };
    assert!(!manager.resolve_approval(&request.id, invalid));
    let valid = ApprovalDecision::Answer {
        answers: [(
            "q1".into(),
            ApprovalAnswer {
                selected: vec!["one".into(), "two".into()],
                custom: Some("additional detail".into()),
            },
        )]
        .into(),
    };
    assert!(manager.resolve_approval(&request.id, valid.clone()));
    assert_eq!(response.await.unwrap(), valid);
    assert!(manager.snapshot().history.is_empty());
}

#[tokio::test]
async fn plan_feedback_cannot_be_replaced_by_tool_approval() {
    let manager = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
    manager.update_config(|config| config.global_allow_tools.push("ExitPlanMode".into()));
    let response = manager.submit_approval(
        AgentKind::ClaudeCode,
        "claude".into(),
        None,
        None,
        None,
        "ExitPlanMode".into(),
        "Plan".into(),
        json!({"plan":"# Plan\nImplement the change."}),
        None,
        SessionSource::Hook,
    );
    let snapshot = manager.snapshot();
    let request = &snapshot.approvals[0];
    assert!(matches!(
        request.interaction,
        ApprovalInteraction::Plan { .. }
    ));
    assert!(manager.resolve_top_approval_via_hotkey(true).is_err());
    assert!(!manager.resolve_approval(&request.id, ApprovalDecision::AlwaysAllowSession));
    let feedback = ApprovalDecision::KeepPlanning {
        message: "Add failure handling.".into(),
    };
    assert!(manager.resolve_approval(&request.id, feedback.clone()));
    assert_eq!(response.await.unwrap(), feedback);
    assert!(manager.snapshot().history.is_empty());
}

#[test]
fn completion_preview_deduplicates_repeated_stop_and_dismisses_exact_reply() {
    let manager = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
    let stop = |text: &str| {
        manager.handle_ipc_request(IpcRequest::LifecycleEvent {
            agent: AgentKind::ClaudeCode,
            session_id: "session".into(),
            event_name: "Stop".into(),
            cwd: None,
            pid: None,
            title_hint: None,
            tool_name: None,
            summary: None,
            reply_preview: Some(text.into()),
            status_hint: None,
            source: Some(SessionSource::Hook),
        })
    };
    stop("Finished");
    let first = manager.snapshot().sessions[0]
        .reply_preview
        .clone()
        .unwrap();
    assert!(manager.dismiss_reply_preview("session", &first.id));
    stop("Finished");
    let duplicate = manager.snapshot().sessions[0]
        .reply_preview
        .clone()
        .unwrap();
    assert_eq!(first.id, duplicate.id);
    assert!(duplicate.dismissed);
    stop("Different reply");
    let second = manager.snapshot().sessions[0]
        .reply_preview
        .clone()
        .unwrap();
    assert_ne!(first.id, second.id);
    assert!(!manager.dismiss_reply_preview("session", &first.id));
    assert!(!second.dismissed);
}
