use crate::{mcp::McpHost, AppSharedState};
use hud_core::clients::{
    apply_pref, build_cards, by_id, cached_facts, current_facts, custom_path_problem, installation, launch_path,
    open_program, read_log, refresh_begin, refresh_finish, refresh_installation, vendor_of, with_session_findings,
    CardInput, ClientCard, Installation, LogSummary, PrefPatch,
};
use hud_core::watchers::refresh_account_quotas_now;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::State;

/// The cards, from the last probe when `cached` is set: the interface shows
/// what it already has and the probes finish behind it. `false` waits for the
/// host and is what an explicit re-probe uses.
fn cards(state: &AppSharedState, host: &McpHost, cached: bool) -> Vec<ClientCard> {
    let snapshot = state.manager.snapshot();
    let facts = if cached { cached_facts() } else { current_facts() };
    let input = CardInput {
        config: &snapshot.config,
        accounts: &snapshot.accounts,
        sessions: &snapshot.sessions,
        facts: &facts,
        logs: &local_logs(),
        now_ms: chrono::Utc::now().timestamp_millis(),
        manus_ready: hud_core::agents::crypto::read_generic_credential("agent-hud/manus").is_some(),
        cached,
    };
    build_cards(&input).into_iter().map(|mut card| {
        if let Some(client) = by_id(&card.id) {
            card.findings = with_session_findings(&card.install, host.card_findings(&client, &snapshot.sessions));
        }
        card
    }).collect()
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

/// Runs a probe off the interface thread and off the async runtime, so a slow
/// host never holds up a click.
async fn probe<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| "Agent HUD could not finish the probe.".to_string())
}

/// The cards as they stand right now. Nothing here waits for the host: the
/// program scan, the versions and the Store answer are asked for in the
/// background and `refresh` on each card says so.
#[tauri::command]
pub async fn list_client_cards(state: State<'_, AppSharedState>, host: State<'_, McpHost>) -> Result<Vec<ClientCard>, String> {
    Ok(cards(&state, &host, true))
}

#[tauri::command]
pub async fn set_client_preference(
    state: State<'_, AppSharedState>,
    host: State<'_, McpHost>,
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
    cards(&state, &host, true).into_iter().find(|card| card.id == id).ok_or_else(|| "missing card".into())
}

#[tauri::command]
pub async fn refresh_client(state: State<'_, AppSharedState>, host: State<'_, McpHost>, id: String) -> Result<ClientCard, String> {
    let vendor = vendor_of(&id).ok_or_else(|| format!("unknown client {id}"))?.to_string();
    if refresh_begin(&vendor) {
        let manager = state.manager.clone();
        let _ = refresh_account_quotas_now(&manager, Vec::new()).await;
        refresh_finish(&vendor);
    }
    cards(&state, &host, true).into_iter().find(|card| card.id == id).ok_or_else(|| "missing card".into())
}

#[tauri::command]
pub async fn set_antigravity_quota_engine(
    window: tauri::WebviewWindow,
    state: State<'_, AppSharedState>,
    engine: hud_core::agents::antigravity::quota_source::QuotaEngine,
) -> Result<hud_core::HudSnapshot, String> {
    crate::account_actions::require_ui_window(&window)?;
    hud_core::watchers::set_antigravity_quota_engine(&state.manager, engine).await;
    super::refresh_account_quotas(state).await
}

/// Opens the client itself. This is not the same as starting a session: a
/// desktop application can be opened and still have no session Agent HUD can
/// drive, which `start_program` answers separately.
#[tauri::command]
pub async fn open_client(state: State<'_, AppSharedState>, id: String) -> Result<(), String> {
    let client = by_id(&id).ok_or_else(|| format!("unknown client {id}"))?;
    let custom = custom_path(&state, &id);
    let path = probe(move || {
        open_program(&id, custom.as_deref())
            .or_else(|| launch_path(&client, &current_facts()).map(PathBuf::from))
    }).await?.ok_or_else(|| "not_installed".to_string())?;
    std::process::Command::new(path).spawn().map_err(|err| err.to_string())?;
    Ok(())
}

fn custom_path(state: &AppSharedState, id: &str) -> Option<String> {
    state.manager.snapshot().config.client_prefs.get(id).and_then(|pref| pref.program_path.clone())
}

fn custom_path_error(problem: &str, raw: &str) -> String {
    match problem {
        "not_absolute" => format!("{raw} is not a full path. Write the whole path to the program."),
        "missing" => format!("{raw} does not exist."),
        "folder" => format!("{raw} is a folder. Write the path to the program inside it."),
        other => format!("{raw} cannot be used ({other})."),
    }
}

/// The unified program answer for one client, with the person's own path
/// applied from the saved configuration.
#[tauri::command]
pub async fn client_installation(state: State<'_, AppSharedState>, id: String) -> Result<Installation, String> {
    if by_id(&id).is_none() {
        return Err(format!("unknown client {id}"));
    }
    let custom = custom_path(&state, &id);
    probe(move || installation(&id, custom.as_deref())).await
}

/// Persists (or clears) the person's own absolute program path. A path that
/// is not absolute or not there is rejected with the reason; until it is
/// cleared it wins over automatic discovery.
#[tauri::command]
pub async fn set_client_program_path(
    state: State<'_, AppSharedState>,
    id: String,
    path: Option<String>,
) -> Result<Installation, String> {
    if by_id(&id).is_none() {
        return Err(format!("unknown client {id}"));
    }
    let cleaned = path.as_deref().map(str::trim).map(|raw| raw.trim_matches('"')).filter(|raw| !raw.is_empty());
    if let Some(raw) = cleaned {
        if let Some(problem) = custom_path_problem(Path::new(raw)) {
            return Err(custom_path_error(problem, raw));
        }
    }
    let stored = cleaned.map(str::to_string);
    let config = state.manager.update_config(|config| {
        config.client_prefs.entry(id.clone()).or_default().program_path = stored;
        // Publish while config changes are serialized. A slower earlier
        // probe cannot overwrite the newer choice.
        hud_core::clients::publish_program_paths_from_config(config);
    });
    let custom = config.client_prefs.get(&id).and_then(|pref| pref.program_path.clone());
    probe(move || installation(&id, custom.as_deref())).await
}

/// Re-probes one client now: drops the cached scan and versions, looks at
/// the Store again and asks the selected program for its version.
#[tauri::command]
pub async fn refresh_client_installation(state: State<'_, AppSharedState>, id: String) -> Result<Installation, String> {
    if by_id(&id).is_none() {
        return Err(format!("unknown client {id}"));
    }
    let custom = custom_path(&state, &id);
    probe(move || refresh_installation(&id, custom.as_deref())).await
}

#[tauri::command]
pub fn client_services(host: State<'_, McpHost>, id: String) -> Result<serde_json::Value, String> {
    let client = by_id(&id).ok_or_else(|| format!("unknown client {id}"))?;
    let (messages, at_stop) = host.client_message_state(&client);
    let mcp_id = crate::mcp::client_setup::mcp_id_for_card(client.id);
    Ok(serde_json::json!({ "messages": messages, "atStop": at_stop, "mcpId": mcp_id }))
}

#[tauri::command]
pub fn install_vscode_bridge(host: State<'_, McpHost>) -> Result<serde_json::Value, String> {
    host.install_vscode_bridge()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::time::Duration;

    /// These tests all drive the host probes — the registry, `PATH`, the Store
    /// and the version asks — which are the slow part of a card build. Two of
    /// them running at once would make the timings below meaningless, so they
    /// take turns.
    static PROBES: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn turn() -> std::sync::MutexGuard<'static, ()> {
        PROBES.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// What a card build does on the interface thread, timed cold (first
    /// build: facts and program scans) and warm (cached). Read-only probes
    /// only; the config lives in a temp dir and log samples are left out.
    #[test]
    fn card_build_is_cold_slow_and_warm_cheap() {
        let _turn = turn();
        let home = TempDir::new().unwrap();
        let manager = hud_core::HudStateManager::new(Some(home.path().join("config.json")), None, "agent-hud-clients-test");
        let snapshot = manager.snapshot();
        let mut timed: Vec<(String, Duration, usize)> = Vec::new();
        for round in ["cold", "warm-1", "warm-2"] {
            let started = std::time::Instant::now();
            let facts = current_facts();
            let input = CardInput {
                config: &snapshot.config,
                accounts: &snapshot.accounts,
                sessions: &snapshot.sessions,
                facts: &facts,
                logs: &HashMap::new(),
                now_ms: chrono::Utc::now().timestamp_millis(),
                manus_ready: false,
                cached: false,
            };
            let cards = build_cards(&input);
            timed.push((round.to_string(), started.elapsed(), cards.len()));
        }
        eprintln!(
            "list_client_cards pipeline: cold={:?} warm1={:?} warm2={:?} cards={}",
            timed[0].1, timed[1].1, timed[2].2, timed[2].2
        );
        assert_eq!(timed[0].2, timed[2].2, "the same clients every round");
        assert!(
            timed[2].1 < Duration::from_millis(1500),
            "a warm build must not block the UI thread: {:?}",
            timed[2].1
        );
    }

    /// What the settings page answers with. The cached build the command
    /// runs must never wait for the host, however cold the process is.
    #[test]
    fn a_cached_card_build_never_waits_for_the_host() {
        let _turn = turn();
        let home = TempDir::new().unwrap();
        let manager = hud_core::HudStateManager::new(Some(home.path().join("config.json")), None, "agent-hud-clients-test-cached");
        let snapshot = manager.snapshot();
        hud_core::clients::forget_saved_paths();
        let started = std::time::Instant::now();
        let facts = cached_facts();
        let input = CardInput {
            config: &snapshot.config,
            accounts: &snapshot.accounts,
            sessions: &snapshot.sessions,
            facts: &facts,
            logs: &HashMap::new(),
            now_ms: chrono::Utc::now().timestamp_millis(),
            manus_ready: false,
            cached: true,
        };
        let cards = build_cards(&input);
        let elapsed = started.elapsed();
        eprintln!("cached card build: {:?} cards={}", elapsed, cards.len());
        assert!(!cards.is_empty(), "the cards appear before any probe answers");
        assert!(elapsed < Duration::from_millis(1500), "a cached build must not block the UI thread: {:?}", elapsed);
    }

    /// The unified installation answer for one client carries every field
    /// the settings page and the composer data need.
    #[test]
    fn installation_answer_carries_selection_and_reasons() {
        let _turn = turn();
        let home = TempDir::new().unwrap();
        let manager = hud_core::HudStateManager::new(Some(home.path().join("config.json")), None, "agent-hud-clients-test-2");
        let custom = manager.snapshot().config.client_prefs.get("codex").and_then(|pref| pref.program_path.clone());
        let install = installation("codex", custom.as_deref());
        assert_eq!(install.client_id, "codex");
        assert_eq!(install.kind, "cli");
        assert!(!install.probed.is_empty(), "the scan names where it looked: {:?}", install.probed.len());
        assert!(install.candidates.iter().all(|candidate| candidate.usable == candidate.reason.is_none()));
    }

    /// A custom path is rejected before it is stored, and a valid absolute
    /// path wins over the automatic candidates.
    #[test]
    fn custom_path_validation_reasons() {
        let _turn = turn();
        let home = TempDir::new().unwrap();
        let config = home.path().join("config.json");
        let manager = hud_core::HudStateManager::new(Some(config.clone()), None, "agent-hud-clients-test-3");
        assert_eq!(custom_path_error("not_absolute", "codex.exe"), "codex.exe is not a full path. Write the whole path to the program.");
        assert_eq!(custom_path_error("missing", "C:\\gone\\codex.exe"), "C:\\gone\\codex.exe does not exist.");
        let exe = config.parent().unwrap().join("tools 我的\\codex.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"not a real program, only a file").unwrap();
        assert_eq!(custom_path_problem(exe.as_path()), None, "absolute and existing passes");
        manager.update_config(|cfg| {
            cfg.client_prefs.entry("codex".into()).or_default().program_path = Some(exe.to_string_lossy().into_owned());
        });
        let custom = manager.snapshot().config.client_prefs.get("codex").and_then(|pref| pref.program_path.clone());
        let install = installation("codex", custom.as_deref());
        assert_eq!(install.selected.as_deref(), Some(exe.to_string_lossy().as_ref()));
        assert_eq!(install.selected_reason, Some("custom_path"));
        assert_eq!(install.custom_problem, None);
        assert_eq!(install.version, None, "a file that is not the program stays version-unknown");
    }

    /// The settings page, the start candidates and the real run must select
    /// one and the same program. Three different test programs stand in for a
    /// self-installed copy, a Store copy and the person's own path.
    #[test]
    fn the_settings_page_the_start_candidates_and_the_real_run_pick_one_program() {
        let _turn = turn();
        let home = TempDir::new().unwrap();
        let config = home.path().join("config.json");
        let manager = hud_core::HudStateManager::new(Some(config.clone()), None, "agent-hud-clients-test-4");
        let program = |name: &str| {
            let exe = home.path().join(name).join("codex.exe");
            std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
            std::fs::write(&exe, b"not a real program, only a probe file").unwrap();
            exe
        };
        let own = program("自定义 工具");
        let self_installed = program("self installed");
        let store = program("store bundle");
        let settings_page = |custom: Option<&str>| installation("codex", custom);
        let start_candidate = |custom: Option<&str>| hud_core::clients::start_program("codex", custom);
        let real_run = |custom: Option<&str>| hud_core::clients::run_program("codex", custom);

        // The person's own path: all three entries name it.
        let own_text = own.to_string_lossy().into_owned();
        let page = settings_page(Some(&own_text));
        assert_eq!(page.selected.as_deref(), Some(own_text.as_str()), "the settings page shows the person's path");
        assert_eq!(page.selected_reason, Some("custom_path"));
        assert_eq!(start_candidate(Some(&own_text)).unwrap(), own, "the start candidate runs the same program");
        assert_eq!(real_run(Some(&own_text)).unwrap(), own, "the real run takes the same program");

        // The self-installed CLI and the Store bundle: the resolver puts the
        // self-installed copy first, and all three entries agree on it.
        let scan = hud_core::clients::resolve(
            &by_id("codex").unwrap(),
            None,
            &hud_core::clients::Scan {
                candidates: vec![
                    hud_core::clients::Candidate {
                        path: self_installed.to_string_lossy().into_owned(),
                        source: "folder",
                        usable: true,
                        reason: None,
                    },
                    hud_core::clients::Candidate {
                        path: store.to_string_lossy().into_owned(),
                        source: "store",
                        usable: true,
                        reason: None,
                    },
                ],
                probed: vec![self_installed.to_string_lossy().into_owned(), store.to_string_lossy().into_owned()],
            },
            &hud_core::clients::HostFacts { probed: true, ..Default::default() },
        );
        assert_eq!(scan.selected.as_deref(), Some(self_installed.to_string_lossy().as_ref()), "the self-installed CLI beats the Store bundle");
        assert_eq!(scan.open_program, scan.selected, "opening the client uses the selected program");
        assert_eq!(scan.start_program, scan.selected, "starting a session uses the same program");
        assert!(scan.candidates.iter().any(|candidate| candidate.source == "store" && candidate.usable), "the Store copy stays listed");

        // A saved path published the way the settings page publishes it is
        // what every entry without a configuration of its own reads.
        manager.update_config(|cfg| {
            cfg.client_prefs.entry("codex".into()).or_default().program_path = Some(own_text.clone());
        });
        hud_core::clients::publish_program_paths_from_config(&manager.snapshot().config);
        assert_eq!(hud_core::clients::saved_program_path("codex").as_deref(), Some(own_text.as_str()));
        assert_eq!(settings_page(None).selected.as_deref(), Some(own_text.as_str()));
        assert_eq!(start_candidate(None).unwrap(), own);
        assert_eq!(real_run(None).unwrap(), own);
        hud_core::clients::forget_saved_paths();
    }
}
