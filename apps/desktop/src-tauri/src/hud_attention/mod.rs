//! Sidebar attention: one claim, one write, and resume only after same-turn evidence.

mod hub;

use hub::{decision_for, Hub, WriteFate};
use hud_core::{ApprovalDecision, HudStateManager};
use serde_json::{json, Value};
use std::sync::{Mutex, OnceLock};
use tokio::sync::broadcast;

pub use hub::{Card, Phase, TurnInfo};

static HUB: OnceLock<Mutex<Hub>> = OnceLock::new();
static CHANGED: OnceLock<broadcast::Sender<()>> = OnceLock::new();

fn poke() {
    let _ = CHANGED.get_or_init(|| broadcast::channel(32).0).send(());
}

pub fn watch() -> broadcast::Receiver<()> {
    CHANGED.get_or_init(|| broadcast::channel(32).0).subscribe()
}

fn lock() -> std::sync::MutexGuard<'static, Hub> {
    HUB.get_or_init(|| Mutex::new(Hub::default())).lock().unwrap_or_else(|err| err.into_inner())
}

pub fn ingest_snapshot(snapshot: &hud_core::HudSnapshot) {
    lock().ingest_snapshot(snapshot);
}

pub fn note_managed(chat: &str, token: &str, turn: &str, summary: &str, allow: bool, high_risk: bool, info: TurnInfo) {
    let mut hub = lock();
    hub.note_managed(chat, token, turn, summary, allow, high_risk);
    hub.describe(chat, turn, info);
    drop(hub);
    poke();
}

pub fn note_progress(chat: &str, turn: &str) {
    lock().note_progress(chat, turn);
}

pub fn withdraw(chat: &str, turn: &str) {
    lock().withdraw(chat, turn);
    poke();
}

pub fn note_turn_end(chat: &str, turn: &str, status: &str, info: TurnInfo) {
    let mut hub = lock();
    hub.note_turn_end(chat, turn, status);
    hub.describe(chat, turn, info);
    drop(hub);
    poke();
}

pub fn pending_count() -> usize {
    lock().pending_count()
}

pub fn cards() -> Vec<Card> {
    lock().cards().into_iter().filter(|c| c.source == "task" || (c.source == "managed" && c.phase != Phase::Finished)).collect()
}

fn action_name(decision: &ApprovalDecision) -> Option<&'static str> {
    match decision {
        ApprovalDecision::AllowOnce => Some("allow_once"),
        ApprovalDecision::Deny { .. } => Some("deny"),
        ApprovalDecision::ApprovePlan { .. } => Some("approve_plan"),
        ApprovalDecision::KeepPlanning { .. } => Some("keep_planning"),
        ApprovalDecision::Answer { .. } => Some("answer"),
        ApprovalDecision::AlwaysAllowSession | ApprovalDecision::Fallback => None,
    }
}

/// Panel, hotkey, and command decisions share this claim. The lock is released before the write.
pub fn claim_native(manager: &HudStateManager, approval_id: &str, decision: ApprovalDecision) -> bool {
    let Some(action) = action_name(&decision) else {
        return manager.resolve_approval(approval_id, decision);
    };
    let id = format!("hook:{approval_id}");
    let nonce = format!("native:{approval_id}:{action}");
    let now = chrono::Utc::now().timestamp_millis();
    {
        let mut hub = lock();
        hub.ingest_snapshot(&manager.snapshot());
        let rev = hub.cards().into_iter().find(|card| card.id == id).map(|card| card.rev).unwrap_or(1);
        match hub.prepare(&id, rev, &nonce, action, false, now) {
            Ok(_) => {}
            Err(err) if err.starts_with("replay:") => return true,
            Err(_) => return hub.cards().into_iter().any(|card| card.id == id && card.writes > 0),
        }
    }
    let wrote = manager.resolve_approval(approval_id, decision);
    lock().finish(&id, &nonce, if wrote { WriteFate::Written } else { WriteFate::Rejected });
    wrote
}

pub fn claim_hotkey(manager: &HudStateManager, workspace: Option<&crate::workspace::Workspace>, approve: bool) -> Result<String, String> {
    let snapshot = manager.snapshot();
    let (id, rev, token, chat, summary) = {
        let mut hub = lock();
        hub.ingest_snapshot(&snapshot);
        let card = hub.cards().into_iter()
            .filter(|card| card.kind == "tool" && card.phase == Phase::Open)
            .min_by_key(|card| card.created_at)
            .ok_or_else(|| "当前没有待审批请求".to_owned())?;
        if approve && card.risk.as_deref() == Some("high") {
            return Err("高危操作禁止快捷键直接放行，请在面板人工确认".into());
        }
        let token = hub.token(&card.id).unwrap_or_default();
        let chat = hub.chat_of(&card.id).unwrap_or_default();
        (card.id, card.rev, token, chat, format!("[{}] {}", card.title, card.summary))
    };
    if id.starts_with("managed:") && workspace.is_none() { return Err("工作台尚未就绪".into()); }
    let action = if approve { "allow_once" } else { "deny" };
    let nonce = format!("hotkey:{token}:{action}");
    lock().prepare(&id, rev, &nonce, action, true, chrono::Utc::now().timestamp_millis())?;
    let decision = if approve {
        ApprovalDecision::AllowOnce
    } else {
        ApprovalDecision::Deny { reason: Some("全局快捷键快速拒绝".into()) }
    };
    let fate = if id.starts_with("managed:") {
        managed_fate(workspace.ok_or("工作台尚未就绪")?, &chat, &token, approve)
    } else if manager.resolve_approval(&token, decision) { WriteFate::Written } else { WriteFate::Rejected };
    let result = lock().finish(&id, &nonce, fate);
    poke();
    match result["phase"].as_str() {
        Some("sent") => Ok(summary),
        Some("unknown") => Err("客户端回执未确认，请查看原会话。".into()),
        _ => Err("审批已被处理".into()),
    }
}

fn managed_fate(workspace: &crate::workspace::Workspace, chat: &str, token: &str, accept: bool) -> WriteFate {
    match workspace.answer_managed(chat, token, accept) {
        Ok(true) => WriteFate::Written,
        Ok(false) => WriteFate::Unknown,
        Err(_) => WriteFate::Rejected,
    }
}

#[tauri::command]
pub fn hud_attention_snapshot() -> Value {
    let items = cards();
    json!({ "epoch": 1, "seq": items.len(), "items": items })
}

#[tauri::command]
pub fn hud_attention_seen(id: String) -> Result<(), String> {
    if !lock().mark_seen(&id) { return Err("That card is not on this computer.".into()); }
    poke();
    Ok(())
}

#[tauri::command]
pub fn hud_attention_open(app: tauri::AppHandle, workspace: tauri::State<'_, crate::workspace::Workspace>, id: String) -> Result<(), String> {
    let chat = lock().chat_of(&id).filter(|chat| !chat.is_empty()).ok_or_else(|| "That result has no session to open.".to_owned())?;
    workspace.focus_managed(&app, &chat)?;
    hud_attention_seen(id)
}

#[tauri::command]
pub fn hud_attention_detail(id: String) -> Result<Card, String> {
    cards().into_iter().find(|card| card.id == id).ok_or_else(|| "That card is not on this computer.".into())
}

#[tauri::command]
pub fn hud_attention_decide(
    state: tauri::State<'_, crate::AppSharedState>,
    workspace: tauri::State<'_, crate::workspace::Workspace>,
    id: String,
    expected_rev: u64,
    nonce: String,
    action: String,
    fields: Option<Value>,
) -> Result<Value, String> {
    let decision = decision_for(&action, fields.as_ref().unwrap_or(&Value::Null))
        .ok_or_else(|| "That action cannot be written back.".to_owned())?;
    let now = chrono::Utc::now().timestamp_millis();
    let (token, chat) = {
        let mut hub = lock();
        hub.ingest_snapshot(&state.manager.snapshot());
        let rev = if expected_rev == 0 {
            hub.cards().into_iter().find(|card| card.id == id).map(|card| card.rev).unwrap_or(0)
        } else {
            expected_rev
        };
        match hub.prepare(&id, rev, &nonce, &action, false, now) {
            Ok(token) => (token, hub.chat_of(&id).unwrap_or_default()),
            Err(err) if err.starts_with("replay:") => {
                let body = err.trim_start_matches("replay:").to_owned();
                return Ok(serde_json::from_str(&body).unwrap_or_else(|_| json!({ "phase": "sent", "replay": true })));
            }
            Err(err) => return Err(err),
        }
    };
    let fate = if let Some(approval_id) = id.strip_prefix("hook:") {
        if state.manager.resolve_approval(approval_id, decision) { WriteFate::Written } else { WriteFate::Rejected }
    } else if id.starts_with("managed:") {
        managed_fate(&workspace, &chat, &token, action == "allow_once")
    } else {
        return Err("That request cannot be answered from this window.".into());
    };
    let result = lock().finish(&id, &nonce, fate);
    poke();
    Ok(result)
}

#[cfg(test)]
mod hub_tests;
