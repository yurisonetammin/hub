//! Ledger cost and account quota for the workbench. Missing data stays unknown.

use super::store::Store;
use super::events::WorkspaceEvent;
use hud_core::{AgentKind, HudStateManager, SessionSource, SessionStatus};
use serde_json::{json, Value};

pub fn annotate(manager: &HudStateManager, store: &Store, value: &mut Value) {
    if !value.is_object() {
        return;
    }
    if value.get("projects").is_some() || value.get("room").is_some() {
        attach_quota(manager, value);
        if let Some(room) = value.get("room").and_then(|item| item.as_str()).map(str::to_owned) {
            apply_costs(manager, store, &room, value);
        }
    }
    if value.get("engine").is_some() {
        attach_chat_usage(manager, value);
    }
}

pub fn mirror(manager: &HudStateManager, store: &Store, event: &WorkspaceEvent) {
    let (chat, status) = match event {
        WorkspaceEvent::ChatState { chat, status, .. } => (chat.as_str(), status.as_str()),
        WorkspaceEvent::ChatItem { chat, .. } | WorkspaceEvent::ChatDelta { chat, .. } => {
            if throttled(chat) {
                return;
            }
            (chat.as_str(), "running")
        }
        _ => return,
    };
    let Ok((name, cwd, engine)) = store.chat_label(chat) else { return };
    let agent = kind_of(&engine).unwrap_or(AgentKind::Codex);
    let session_status = match status {
        "running" | "stopping" => SessionStatus::Running,
        "approval" => SessionStatus::WaitingApproval,
        "failed" => SessionStatus::Error,
        _ => SessionStatus::Idle,
    };
    manager.upsert_watcher_session(
        agent,
        format!("workspace-managed:{chat}"),
        Some(cwd),
        None,
        Some(format!("{name} · workbench")),
        session_status,
        format!("workbench {status}"),
        SessionSource::Process,
        chrono::Utc::now().timestamp_millis(),
    );
}

fn throttled(chat: &str) -> bool {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static LAST: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
    let Ok(mut guard) = LAST.lock() else { return false };
    let map = guard.get_or_insert_with(HashMap::new);
    let now = Instant::now();
    if map.get(chat).is_some_and(|at| now.duration_since(*at) < Duration::from_secs(5)) {
        return true;
    }
    map.insert(chat.to_owned(), now);
    false
}

fn attach_quota(manager: &HudStateManager, value: &mut Value) {
    let snap = manager.snapshot();
    let mut best: Option<f64> = None;
    for account in &snap.accounts {
        for window in &account.windows {
            if let Some(pct) = window.used_pct.filter(|pct| pct.is_finite()) {
                best = Some(best.map_or(pct, |current| current.max(pct)));
            }
        }
    }
    match best {
        Some(used) => {
            value["usedPct"] = json!(used);
            value["warnPct"] = json!(snap.config.glow_warn_pct);
            value["quotaKnown"] = json!(true);
            value["quotaStatus"] = json!(super::store::budget_gate::quota_status(used, snap.config.glow_warn_pct));
        }
        None => {
            value["quotaKnown"] = json!(false);
            value["quotaStatus"] = json!("unknown");
        }
    }
}

fn apply_costs(manager: &HudStateManager, store: &Store, room: &str, value: &mut Value) {
    let Ok(rows) = store.ledger_tasks(room) else { return };
    for (task, engine, native) in rows {
        let Some(agent) = kind_of(&engine) else { continue };
        let Some(detail) = manager.ledger_session_detail(agent, &native) else { continue };
        let input = i64::try_from(detail.totals.tokens.input).unwrap_or(i64::MAX);
        let output = i64::try_from(detail.totals.tokens.output).unwrap_or(i64::MAX);
        let cache = i64::try_from(detail.totals.tokens.cache_read).unwrap_or(i64::MAX);
        let _ = store.note_cost(&task, detail.totals.cost_usd, input, output, cache);
        if let Some(item) = value.get_mut("items").and_then(|items| items.as_array_mut()).and_then(|items| items.iter_mut().find(|item| item["id"] == task)) {
            item["costUsd"] = json!(detail.totals.cost_usd);
            item["tokensIn"] = json!(input);
            item["tokensOut"] = json!(output);
            item["tokensCache"] = json!(cache);
            item["costKnown"] = json!(true);
        }
    }
}

fn attach_chat_usage(manager: &HudStateManager, value: &mut Value) {
    let engine = value.get("engine").and_then(|item| item.as_str()).unwrap_or("");
    let native = value.get("native").and_then(|item| item.as_str()).filter(|item| !item.is_empty());
    let usage = native.and_then(|native| kind_of(engine).and_then(|agent| manager.ledger_session_detail(agent, native)));
    value["usage"] = match usage {
        Some(detail) => json!({
            "known": true,
            "costUsd": detail.totals.cost_usd,
            "tokensIn": detail.totals.tokens.input,
            "tokensOut": detail.totals.tokens.output,
            "cache": detail.totals.tokens.cache_read,
        }),
        None => json!({ "known": false }),
    };
}

fn kind_of(engine: &str) -> Option<AgentKind> {
    match engine {
        "kimi-cli" => Some(AgentKind::Kimi),
        other => other.parse::<AgentKind>().ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_accounts_stay_unknown() {
        let manager = HudStateManager::new(None, None, "wave2-budget");
        let mut value = json!({"projects": [], "room": null, "items": []});
        attach_quota(&manager, &mut value);
        assert_eq!(value["quotaKnown"], false);
        assert_eq!(value["quotaStatus"], "unknown");
        assert!(value.get("usedPct").is_none());
    }
}
