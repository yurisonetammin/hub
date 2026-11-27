use super::cards::extract_cards;
use super::requests::{Dismissed, Requests};
use super::thread_state::{completed_reply, ThreadState};
use hud_core::{
    ApprovalAnswer, ApprovalDecision, ApprovalInteraction, HudStateManager, NativeReceiptState,
};
use serde_json::{json, Value};
use tokio::sync::mpsc;

fn browser_request() -> Value {
    json!({
        "id":42,
        "method":"mcpServer/elicitation/request",
        "completed":false,
        "params":{"threadId":"thread","turnId":"turn","mode":"form","message":"Allow site access?",
            "_meta":{"codex_approval_kind":"mcp_tool_call","connector_id":"browser-use",
                "tool_name":"access_browser_origin","persist":["session"]}}
    })
}

fn browser_state() -> Value {
    json!({
        "requests":[browser_request()],
        "turns":[{"turnId":"turn","params":{"approvalsReviewer":"user"}}],
        "currentPermissions":{"approvalsReviewer":"user"}
    })
}

#[test]
fn browser_card_uses_exact_turn_reviewer_and_validated_receipts() {
    let mut state = browser_state();
    state["turns"][0]["params"] = json!({"approvalsReviewer":"auto"});
    assert!(extract_cards(&state, "thread").unwrap().is_empty());
    let mut cards = extract_cards(&browser_state(), "thread").unwrap();
    let reply = cards
        .remove(0)
        .reply(
            "hud",
            "thread",
            "owner",
            None,
            ApprovalDecision::AlwaysAllowSession,
        )
        .unwrap();
    assert_eq!(
        reply.frame["params"]["response"]["_meta"]["persist"],
        "session"
    );
    let mut ack = json!({
        "type":"response","resultType":"success","handledByClientId":"someone-else",
        "result":{"method":reply.frame["method"],"result":{"ok":true}}
    });
    assert!(matches!(
        reply.classify(&ack),
        NativeReceiptState::Uncertain
    ));
    ack["handledByClientId"] = json!("owner");
    assert!(matches!(
        reply.classify(&ack),
        NativeReceiptState::Confirmed
    ));
    assert!(matches!(
        reply.classify(&json!({"resultType":"error","error":"request-not-found"})),
        NativeReceiptState::Failed
    ));
    assert!(matches!(
        reply.classify(&json!({"resultType":"error","error":"request-timeout"})),
        NativeReceiptState::Uncertain
    ));
}

#[test]
fn native_question_reply_targets_exact_turn_and_key() {
    let mut state = json!({"requests":[],"turns":[{
        "turnId":"turn","status":"inProgress","items":[
            {"type":"agentMessage","id":"source","questions":[{"title":"Pick a color","options":["Teal","Violet"]}]}
        ]
    }]});
    let mut cards = extract_cards(&state, "thread").unwrap();
    let request = cards.remove(0);
    let ApprovalInteraction::Question { questions } = &request.interaction else {
        panic!("expected question");
    };
    let key = questions[0].key.clone();
    let selected = ApprovalAnswer {
        selected: vec!["Violet".into()],
        custom: None,
    };
    let reply = request
        .reply(
            "hud",
            "thread",
            "owner",
            Some(r"C:\repo"),
            ApprovalDecision::Answer {
                answers: [(key, selected)].into(),
            },
        )
        .unwrap();
    assert_eq!(reply.frame["method"], "thread-follower-steer-turn");
    let input = reply.frame["params"]["input"][0].clone();
    assert!(input["text"].as_str().unwrap().contains("Violet"));
    let mut ack = json!({
        "type":"response","resultType":"success","handledByClientId":"owner",
        "result":{"method":"thread-follower-steer-turn","result":{"result":{"turnId":"another"}}}
    });
    assert!(matches!(
        reply.classify(&ack),
        NativeReceiptState::Uncertain
    ));
    ack["result"]["result"]["result"]["turnId"] = json!("turn");
    assert!(matches!(
        reply.classify(&ack),
        NativeReceiptState::Confirmed
    ));
    state["turns"][0]["items"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"userMessage","content":[input]}));
    assert!(extract_cards(&state, "thread").unwrap().is_empty());
}

#[tokio::test]
async fn reconnect_never_resends_a_dismissed_native_request() {
    let manager = HudStateManager::new(None, None, "test");
    let mut dismissed = Dismissed::default();
    let (tx, mut rx) = mpsc::channel(4);
    let mut requests = Requests::new(&manager, &mut dismissed, tx.clone());
    let state = browser_state();
    requests.reconcile("thread", "owner", &state, "hud", 1);
    let id = manager.snapshot().approvals[0].id.clone();
    assert!(manager.resolve_approval(&id, ApprovalDecision::AllowOnce));
    let decision = rx.recv().await.unwrap();
    assert!(requests.prepare_reply(decision).is_some());
    drop(requests);

    assert!(matches!(
        manager.snapshot().native_receipts[0].state,
        NativeReceiptState::Uncertain
    ));
    let mut reconnected = Requests::new(&manager, &mut dismissed, tx);
    reconnected.reconcile("thread", "owner", &state, "hud", 1);
    assert!(manager.snapshot().approvals.is_empty());
    reconnected.reconcile("thread", "owner", &json!({"requests":[]}), "hud", 1);
    reconnected.reconcile("thread", "owner", &state, "hud", 1);
    assert_eq!(manager.snapshot().approvals.len(), 1);
}

#[test]
fn matching_revision_and_observed_turn_are_required_for_live_completion() {
    let initial = json!({"type":"snapshot","revision":1,"conversationState":{
        "requests":[],"turns":[{"turnId":"turn","status":"inProgress","items":[]}]
    }});
    let next = json!({"type":"patches","baseRevision":1,"revision":2,"patches":[
        {"op":"replace","path":["turns",0,"status"],"value":"completed"},
        {"op":"add","path":["turns",0,"items",0],"value":{"type":"agentMessage","text":"New response."}}
    ]});
    assert!(ThreadState::update(None, &next).is_none());
    let before = ThreadState::update(None, &initial).unwrap();
    let mut observed = None;
    assert_eq!(completed_reply(&before.value, &mut observed), None);
    let completed = ThreadState::update(Some(before), &next).unwrap();
    assert_eq!(
        completed_reply(&completed.value, &mut observed).as_deref(),
        Some("New response.")
    );
    assert_eq!(completed_reply(&completed.value, &mut observed), None);
}
