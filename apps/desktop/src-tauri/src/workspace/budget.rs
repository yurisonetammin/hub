//! Ledger cost and account quota for the workbench. Missing data stays unknown.

use super::store::Store;
use super::events::WorkspaceEvent;
use hud_core::{ActiveAgentView, AgentKind, HudStateManager, SessionSource, SessionStatus};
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
    value["quotaRings"] = quota_rings_from(&snap.accounts, &snap.active_agents);
}

pub(super) fn quota_rings(manager: &HudStateManager) -> Value {
    let snapshot = manager.snapshot();
    quota_rings_from(&snapshot.accounts, &snapshot.active_agents)
}

fn quota_rings_from(accounts: &[hud_core::agents::types::AccountQuotaView], open: &[ActiveAgentView]) -> Value {
    let mut picked: Vec<(u8, Value)> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for account in accounts {
        let key = format!("{:?}", account.agent);
        if seen.contains(&key) { continue; }
        if !open.iter().any(|item| item.confirmed && item.instance_count > 0 && item.agent == account.agent) { continue; }
        let rem_pct = account.windows.iter()
            .filter_map(|w| w.remaining_pct.filter(|v| v.is_finite()).or_else(|| w.used_pct.filter(|v| v.is_finite()).map(|u| (100.0 - u).clamp(0.0, 100.0))))
            .reduce(f64::min);
        let item = if let Some(pct) = rem_pct {
            let rounded = pct.round().clamp(0.0, 100.0);
            json!({ "agent": account.agent, "label": account.provider, "kind": "pct", "value": rounded, "display": format!("{}%", rounded as u64) })
        } else if let Some(bal) = account.balance.filter(|v| v.is_finite()) {
            let pct = (bal.clamp(0.0, 100.0)).round();
            json!({ "agent": account.agent, "label": account.provider, "kind": "balance", "value": pct, "display": format!("{bal:.1}") })
        } else {
            continue;
        };
        seen.insert(key);
        let rank = match account.agent {
            AgentKind::ClaudeCode => 0,
            AgentKind::Codex => 1,
            AgentKind::Antigravity => 2,
            AgentKind::DeepSeek => 3,
            AgentKind::GeminiCli => 4,
            _ => 5,
        };
        picked.push((rank, item));
    }
    picked.sort_by_key(|(rank, _)| *rank);
    json!(picked.into_iter().take(4).map(|(_, item)| item).collect::<Vec<_>>())
}

fn apply_costs(manager: &HudStateManager, store: &Store, room: &str, value: &mut Value) {
    let Ok(rows) = store.ledger_tasks(room) else { return };
    for (task, cost, input, output, cache) in unique_costs(&rows, |engine, native| {
        let agent = kind_of(engine)?;
        let detail = manager.ledger_session_detail(agent, native)?;
        let input = i64::try_from(detail.totals.tokens.input).unwrap_or(i64::MAX);
        let output = i64::try_from(detail.totals.tokens.output).unwrap_or(i64::MAX);
        let cache = i64::try_from(detail.totals.tokens.cache_read).unwrap_or(i64::MAX);
        Some((detail.totals.cost_usd, input, output, cache))
    }) {
        let _ = store.note_cost(&task, cost, input, output, cache);
        paint_cost(value, &task, cost, input, output, cache);
    }
}

/// One native session total is stored on a single task. Later rows of the same session are zero.
fn unique_costs(rows: &[(String, String, String)], mut cost_of: impl FnMut(&str, &str) -> Option<(f64, i64, i64, i64)>) -> Vec<(String, f64, i64, i64, i64)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut priced = Vec::new();
    for (task, engine, native) in rows {
        let key = format!("{engine}\0{native}");
        if seen.contains(&key) {
            priced.push((task.clone(), 0.0, 0, 0, 0));
            continue;
        }
        if let Some((cost, input, output, cache)) = cost_of(engine, native) {
            seen.insert(key);
            priced.push((task.clone(), cost, input, output, cache));
        }
    }
    priced
}

fn paint_cost(value: &mut Value, task: &str, cost: f64, input: i64, output: i64, cache: i64) {
    if let Some(item) = value.get_mut("items").and_then(|items| items.as_array_mut()).and_then(|items| items.iter_mut().find(|item| item["id"] == task)) {
        item["costUsd"] = json!(cost);
        item["tokensIn"] = json!(input);
        item["tokensOut"] = json!(output);
        item["tokensCache"] = json!(cache);
        item["costKnown"] = json!(true);
    }
    if let Some(item) = value.get_mut("groups").and_then(Value::as_array_mut).into_iter().flatten()
        .filter_map(|group| group["items"].as_array_mut()).flatten().find(|item| item["id"] == task)
    {
        item["cost"] = json!(cost);
        item["tokens"] = json!(input.saturating_add(output));
    }
}

#[cfg(test)]
fn attribute_once(store: &Store, rows: &[(String, String, String)], cost: f64) {
    for (task, amount, input, output, cache) in unique_costs(rows, |_, _| Some((cost, 0, 0, 0))) {
        let _ = store.note_cost(&task, amount, input, output, cache);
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

    fn tasks(store: &Store, room: &str, chat_name: &str) -> (String, Vec<(String, String, String)>) {
        let dir = store.0.parent().unwrap();
        let chat = store.create_chat(room, chat_name, dir.to_str().unwrap(), "codex").unwrap();
        store.bind_chat(&chat, "native-1").unwrap();
        let bot = store.snapshot(Some(room)).unwrap()["members"][0]["id"].as_str().unwrap().to_owned();
        for (id, prompt) in [("t1", "one"), ("t2", "two"), ("t3", "three")] {
            store.assign(room, &bot, prompt, id).unwrap();
        }
        (chat, store.ledger_tasks(room).unwrap())
    }

    fn paused(store: &Store, room: &str) -> bool {
        store.snapshot(Some(room)).unwrap()["policy"]["paused"].as_bool().unwrap_or(false)
    }

    fn spent(store: &Store, room: &str) -> f64 {
        store.snapshot(Some(room)).unwrap()["items"].as_array().unwrap().iter().map(|item| item["costUsd"].as_f64().unwrap_or(0.0)).sum()
    }

    #[test]
    fn one_session_cost_is_not_multiplied_across_tasks() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let store = Store::initialize(dir.path().join("ws.sqlite")).unwrap();
        let room = store.open_project(dir.path(), "Main").unwrap();
        let (_chat, rows) = tasks(&store, &room, "Codex");
        assert_eq!(rows.len(), 3);
        store.set_budgets(&room, Some(5.0), None).unwrap();
        attribute_once(&store, &rows, 2.0);
        assert!((spent(&store, &room) - 2.0).abs() < 1e-9);
        assert!(store.claim().unwrap().is_some());
        assert!(!paused(&store, &room));
        let rows = store.ledger_tasks(&room).unwrap();
        attribute_once(&store, &rows, 5.0);
        assert!((spent(&store, &room) - 5.0).abs() < 1e-9);
        assert!(store.claim().unwrap().is_none());
        assert!(paused(&store, &room));
    }

    #[test]
    fn task_budget_still_pauses_on_the_real_session_total() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let store = Store::initialize(dir.path().join("ws.sqlite")).unwrap();
        let room = store.open_project(dir.path(), "Main").unwrap();
        let (_chat, rows) = tasks(&store, &room, "Codex");
        store.set_budgets(&room, Some(100.0), Some(2.0)).unwrap();
        attribute_once(&store, &rows, 2.0);
        assert!(store.claim().unwrap().is_none());
        assert!(paused(&store, &room));
    }
}
