use super::hub::{decision_for, Hub, Phase, WriteFate};
use hud_core::{ApprovalInteraction, ApprovalRequest, AgentKind, RiskLevel};
use serde_json::json;

fn request(id: &str, summary: &str, expires: i64, risk: RiskLevel) -> ApprovalRequest {
    ApprovalRequest {
        id: id.into(), session_id: "sess".into(), agent: AgentKind::Codex,
        cwd: Some("E:/work".into()), tool_name: "Bash".into(), summary: summary.into(),
        raw_args: json!({ "command": summary }), risk_level: risk, risk_reason: None,
        created_at_ms: 10, expires_at_ms: expires, interaction: ApprovalInteraction::Tool,
        allows_session_rule: Some(false),
    }
}

#[test]
fn hook_allow_is_one_write_and_resume_waits_for_the_same_turn() {
    let mut hub = Hub::default();
    hub.note_request(&request("a", "echo hi", 5_000, RiskLevel::Normal));
    let id = "hook:a";
    hub.prepare(id, 1, "n1", "allow_once", false, 20).unwrap();
    let sent = hub.finish(id, "n1", WriteFate::Written);
    assert_eq!(sent["writes"], 1);
    assert_eq!(hub.cards()[0].phase, Phase::Sent);
    hub.note_progress("sess", "other-turn");
    assert_eq!(hub.cards()[0].phase, Phase::Sent);
    hub.note_progress("sess", "sess");
    assert_eq!(hub.cards()[0].phase, Phase::Resumed);
    hub.note_turn_end("sess", "sess", "completed");
    hub.note_turn_end("sess", "sess", "completed");
    assert_eq!(hub.cards()[0].writes, 1);
    assert!(hub.cards().iter().any(|card| card.kind == "completed" && card.source == "task"));
}

#[test]
fn a_repeated_nonce_and_a_second_claim_do_not_write_again() {
    let mut hub = Hub::default();
    hub.note_request(&request("a", "echo hi", 5_000, RiskLevel::Normal));
    let id = "hook:a";
    hub.prepare(id, 1, "n1", "allow_once", false, 20).unwrap();
    assert!(hub.prepare(id, 2, "n2", "allow_once", false, 20).is_err());
    hub.finish(id, "n1", WriteFate::Written);
    assert!(hub.prepare(id, 1, "n1", "allow_once", false, 20).unwrap_err().starts_with("replay:"));
    assert_eq!(hub.cards()[0].writes, 1);
}

#[test]
fn expired_and_unwritable_requests_write_nothing() {
    let mut hub = Hub::default();
    hub.note_request(&request("old", "echo hi", 5, RiskLevel::Normal));
    assert!(hub.prepare("hook:old", 1, "n", "allow_once", false, 50).is_err());
    assert_eq!(hub.cards()[0].writes, 0);
    assert_eq!(hub.cards()[0].phase, Phase::Expired);

    hub.note_managed("chat", "token-1", "token-1", "needs the original client", false, false);
    let managed = hub.cards().into_iter().find(|card| card.source == "managed").unwrap();
    assert!(managed.actions.iter().all(|action| action != "allow_once"));
    assert_eq!(managed.phase, Phase::External);
}

#[test]
fn managed_stand_in_records_one_write_then_same_turn_output() {
    let mut hub = Hub::default();
    let mut sink = Vec::new();
    hub.note_managed("chat", "token-7", "req-7", "cargo test", true, false);
    let id = hub.cards()[0].id.clone();
    let rev = hub.cards()[0].rev;
    let token = hub.prepare(&id, rev, "once", "allow_once", false, 10).unwrap();
    assert_eq!(token, "token-7");
    sink.push(token);
    let body = hub.finish(&id, "once", WriteFate::Written);
    assert_eq!(body["phase"], "sent");
    assert_ne!(hub.cards()[0].phase, Phase::Resumed);
    hub.note_progress("chat", "req-7:item");
    assert_eq!(hub.cards()[0].phase, Phase::Resumed);
    hub.note_turn_end("chat", "req-7", "completed");
    hub.note_turn_end("chat", "req-7", "completed");
    assert_eq!(sink.len(), 1);
    assert_eq!(hub.cards()[0].writes, 1);
    assert_eq!(hub.cards().iter().filter(|card| card.source == "task" && card.kind == "completed").count(), 1);
}

#[test]
fn same_title_in_two_projects_stays_two_cards() {
    let mut hub = Hub::default();
    hub.note_request(&request("one", "cargo test", 5_000, RiskLevel::Normal));
    let mut other = request("two", "cargo test", 5_000, RiskLevel::Normal);
    other.session_id = "other".into();
    hub.note_request(&other);
    assert_eq!(hub.cards().len(), 2);
    hub.prepare("hook:one", 1, "n", "allow_once", false, 10).unwrap();
    hub.finish("hook:one", "n", WriteFate::Written);
    assert_eq!(hub.cards().iter().find(|card| card.id == "hook:two").unwrap().phase, Phase::Open);
}

#[test]
fn unknown_write_does_not_become_resumed() {
    let mut hub = Hub::default();
    hub.note_managed("chat", "token", "token", "cargo test", true, true);
    let id = hub.cards()[0].id.clone();
    let rev = hub.cards()[0].rev;
    assert!(hub.prepare(&id, rev, "hot", "allow_once", true, 10).is_err());
    hub.prepare(&id, rev, "panel", "allow_once", false, 10).unwrap();
    hub.finish(&id, "panel", WriteFate::Unknown);
    hub.note_progress("chat", "token");
    assert_eq!(hub.cards()[0].phase, Phase::Unknown);
    assert_eq!(hub.cards()[0].writes, 0);
    let rev = hub.cards()[0].rev;
    let again = hub.prepare(&id, rev, "again", "allow_once", false, 10).unwrap_err();
    assert!(again.starts_with("replay:"));
    assert_eq!(hub.cards()[0].writes, 0);
}

#[test]
fn zero_deadline_stays_open_and_the_next_request_is_separate() {
    let mut hub = Hub::default();
    hub.note_request(&request("forever", "echo", 0, RiskLevel::Normal));
    assert!(hub.cards()[0].expires_at.is_none());
    hub.prepare("hook:forever", 1, "n", "allow_once", false, 90_000).unwrap();
    hub.note_managed("chat", "t1", "t1", "first", true, false);
    let first = hub.cards().into_iter().find(|card| card.summary == "first").unwrap();
    hub.prepare(&first.id, first.rev, "n1", "allow_once", false, 10).unwrap();
    hub.finish(&first.id, "n1", WriteFate::Written);
    hub.note_turn_end("chat", "t1", "completed");
    hub.note_managed("chat", "t2", "t2", "second", true, false);
    let open: Vec<_> = hub.cards().into_iter().filter(|card| card.phase == Phase::Open).collect();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].summary, "second");
}

#[test]
fn a_read_only_replacement_drops_the_old_allow_action() {
    let mut hub = Hub::default();
    hub.note_managed("b", "t1", "t1", "run", true, false);
    hub.note_managed("b", "t2", "t2", "read only", false, true);
    let card = hub.cards().into_iter().find(|card| card.phase == Phase::External).unwrap();
    assert!(card.actions.iter().all(|action| action != "allow_once"));
    assert_eq!(card.risk.as_deref(), Some("high"));
    assert_eq!(card.phase, Phase::External);
}

#[test]
fn plan_fields_keep_accept_edits_and_the_original_note() {
    let plain = decision_for("approve_plan", &json!({ "accept_edits": false })).unwrap();
    assert!(matches!(plain, hud_core::ApprovalDecision::ApprovePlan { accept_edits: false }));
    let edits = decision_for("approve_plan", &json!({ "accept_edits": true })).unwrap();
    assert!(matches!(edits, hud_core::ApprovalDecision::ApprovePlan { accept_edits: true }));
    let note = decision_for("keep_planning", &json!({ "message": "请保留现有接口" })).unwrap();
    match note {
        hud_core::ApprovalDecision::KeepPlanning { message } => assert_eq!(message, "请保留现有接口"),
        _ => panic!("expected the planning note"),
    }
}

#[test]
fn stopping_the_turn_closes_the_pending_card_with_no_write() {
    let mut hub = Hub::default();
    hub.note_managed("chat", "tok", "req", "run this", true, false);
    let card = hub.cards().into_iter().find(|card| card.phase == Phase::Open).unwrap();
    hub.note_turn_end("chat", "req", "stopped");
    assert!(hub.prepare(&card.id, card.rev, "late", "allow_once", true, 10).is_err());
    let kept = hub.cards().into_iter().find(|item| item.id == card.id).unwrap();
    assert_ne!(kept.phase, Phase::Open);
    assert_eq!(kept.writes, 0);
    assert_eq!(hub.cards().into_iter().filter(|item| item.source == "task").count(), 1);
    hub.note_turn_end("chat", "alone", "completed");
    assert_eq!(hub.cards().into_iter().filter(|item| item.source == "task" && item.kind == "completed").count(), 1);
}

#[test]
fn outcome_supersedes_receipts_and_progress_only_for_its_turn() {
    for fate in [WriteFate::Unknown, WriteFate::Written, WriteFate::Rejected] {
        let mut hub = Hub::default();
        hub.note_managed("chat", "token", "turn", "run", true, false);
        let card = hub.cards()[0].clone();
        hub.prepare(&card.id, 1, "nonce", "allow_once", false, 1).unwrap();
        hub.finish(&card.id, "nonce", fate);
        hub.note_progress("chat", "turn:output");
        hub.note_turn_end("chat", "turn", "completed");
        hub.note_turn_end("chat", "turn", "stopped");
        hub.note_managed("chat", "other", "turn", "late", true, false);
        let cards = hub.cards();
        assert_eq!(cards.len(), 2);
        assert!(cards.iter().all(|c| c.phase == Phase::Finished && c.actions.is_empty()));
        assert_eq!(cards[1].kind, "completed");
        hub.note_managed("chat", "new", "next", "next", true, false);
        assert_eq!(hub.cards()[2].phase, Phase::Open);
    }
}

#[test]
fn failure_during_dispatch_cannot_resurrect_the_card() {
    let mut hub = Hub::default();
    hub.note_managed("chat", "tok", "r", "cmd", true, true);
    let id = hub.cards()[0].id.clone();
    hub.prepare(&id, 1, "n", "allow_once", false, 0).unwrap();
    hub.note_turn_end("chat", "r", "failed");
    hub.finish(&id, "n", WriteFate::Unknown);
    assert_eq!(hub.cards()[0].phase, Phase::Finished);
    assert_eq!(hub.cards()[1].kind, "error");
    assert!(hub.prepare(&id, 1, "n2", "allow_once", false, 0).is_err());
}

#[test]
fn managed_count_excludes_hooks_and_keeps_an_uncertain_receipt_visible() {
    let mut hub = Hub::default();
    hub.note_request(&request("hook", "sample", 0, RiskLevel::Normal));
    hub.note_managed("a", "token", "turn", "test", true, false);
    hub.note_managed("b", "other", "turn", "needs input", false, false);
    assert_eq!(hub.pending_count(), 2);
    let item = hub.cards()[1].clone();
    hub.prepare(&item.id, item.rev, "nonce", "allow_once", false, 10).unwrap();
    hub.finish(&item.id, "nonce", WriteFate::Unknown);
    assert_eq!(hub.pending_count(), 1);
    assert_eq!(hub.cards()[1].phase, Phase::Unknown);
    hub.withdraw("b", "turn");
    assert_eq!(hub.pending_count(), 0);
    hub.note_turn_end("a", "turn", "interrupted");
    assert_eq!(hub.cards()[1].phase, Phase::Finished);
}
