use crate::{mcp::McpHost, AppSharedState};
use hud_core::clients::{
    apply_pref, build_cards, by_id, current_facts, launch_path, read_log, refresh_begin,
    refresh_finish, vendor_of, CardInput, ClientCard, LogSummary, PrefPatch,
};
use hud_core::watchers::refresh_account_quotas_now;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::State;

fn cards(state: &AppSharedState) -> Vec<ClientCard> {
    let snapshot = state.manager.snapshot();
    let input = CardInput {
        config: &snapshot.config,
        accounts: &snapshot.accounts,
        sessions: &snapshot.sessions,
        facts: &current_facts(),
        logs: &local_logs(),
        now_ms: chrono::Utc::now().timestamp_millis(),
        manus_ready: hud_core::agents::crypto::read_generic_credential("agent-hud/manus").is_some(),
    };
    build_cards(&input)
}

fn local_logs() -> HashMap<String, LogSummary> {
    let mut logs = HashMap::new();
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return logs;
    };
    insert_log(&mut logs, "command_code", "command", &home, &[".command-code/sessions", ".cmdc/sessions"]);
    insert_log(&mut logs, "prime_agent", "prime", &home, &[".prime-agent/sessions"]);
    insert_log(&mut logs, "muse_code", "muse", &home, &[".muse/logs", ".muse"]);
    logs
}

fn insert_log(logs: &mut HashMap<String, LogSummary>, id: &str, kind: &str, home: &Path, dirs: &[&str]) {
    if let Some(text) = read_sample(home, dirs) {
        logs.insert(id.to_string(), read_log(kind, &text));
    }
}

fn read_sample(home: &Path, dirs: &[&str]) -> Option<String> {
    for rel in dirs {
        let Ok(entries) = fs::read_dir(home.join(rel)) else {
            continue;
        };
        for entry in entries.flatten().take(8) {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if let Ok(text) = fs::read_to_string(&path) {
                if !text.trim().is_empty() {
                    return Some(text.chars().take(80_000).collect());
                }
            }
        }
    }
    None
}

#[tauri::command]
pub fn list_client_cards(state: State<'_, AppSharedState>) -> Vec<ClientCard> {
    cards(&state)
}

#[tauri::command]
pub fn set_client_preference(
    state: State<'_, AppSharedState>,
    id: String,
    enabled: Option<bool>,
    live: Option<bool>,
    notify_done: Option<bool>,
    answer: Option<bool>,
    auto_approve: Option<bool>,
) -> Result<ClientCard, String> {
    if by_id(&id).is_none() {
        return Err(format!("unknown client {id}"));
    }
    let patch = PrefPatch { enabled, live, notify_done, answer, auto_approve };
    state.manager.update_config(|config| {
        let _ = apply_pref(&mut config.client_prefs, &id, &patch);
    });
    if enabled == Some(false) || answer == Some(false) {
        state.manager.release_client(&id);
    }
    cards(&state).into_iter().find(|card| card.id == id).ok_or_else(|| "missing card".into())
}

#[tauri::command]
pub async fn refresh_client(state: State<'_, AppSharedState>, id: String) -> Result<ClientCard, String> {
    let vendor = vendor_of(&id).ok_or_else(|| format!("unknown client {id}"))?.to_string();
    if refresh_begin(&vendor) {
        let manager = state.manager.clone();
        let _ = refresh_account_quotas_now(&manager, Vec::new()).await;
        refresh_finish(&vendor);
    }
    cards(&state).into_iter().find(|card| card.id == id).ok_or_else(|| "missing card".into())
}

#[tauri::command]
pub fn open_client(id: String) -> Result<(), String> {
    let client = by_id(&id).ok_or_else(|| format!("unknown client {id}"))?;
    let facts = current_facts();
    let path = launch_path(&client, &facts).ok_or_else(|| "not_installed".to_string())?;
    std::process::Command::new(path).spawn().map_err(|err| err.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn client_services(host: State<'_, McpHost>, id: String) -> Result<serde_json::Value, String> {
    let client = by_id(&id).ok_or_else(|| format!("unknown client {id}"))?;
    let (messages, at_stop) = host.client_message_state(&client);
    let mcp_id = match client.id {
        "claude_code" => Some("claude"),
        "codex" | "codex-desktop" | "codex-ide" => Some("codex"),
        "cursor" | "trae" | "workbuddy" | "opencode" | "pi" => Some(client.id),
        _ => None,
    };
    Ok(serde_json::json!({ "messages": messages, "atStop": at_stop, "mcpId": mcp_id }))
}
