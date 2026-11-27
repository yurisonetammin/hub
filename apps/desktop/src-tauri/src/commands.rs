use crate::{bindings_from_config, position_windows, AppSharedState};
use chrono::{Duration as ChronoDuration, Local, Utc};
use hud_core::{
    agents::registry, hooks_config, watchers::refresh_account_quotas_now, AgentKind,
    ApprovalDecision, DockSide, E2eHookTestResult, GlowMode, HealthDiagnostics, HookConfigStatus,
    HudSnapshot, IpcRequest, IpcResponse, MonitorInfoView, MotionLevel, RailSnapMode,
    SessionSource, SessionStatus, ThemePreset,
};
use hud_l10n::tr;
use hud_platform_win::{
    autostart,
    http_ipc::check_http_bridge_health,
    ipc::send_ipc_request,
    notify::show_windows_toast,
    process::configure_no_window_tokio,
    window::{enumerate_monitors, snap_rail_y_ratio, work_area_for_monitor},
    wsl::{discover_running_wsl_homes, list_running_wsl_distros},
};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};
use tokio::io::AsyncWriteExt;

pub mod interaction;

#[tauri::command]
pub fn get_snapshot(state: State<'_, AppSharedState>) -> HudSnapshot {
    state.manager.snapshot()
}

#[tauri::command]
pub async fn refresh_account_quotas(state: State<'_, AppSharedState>) -> Result<HudSnapshot, String> {
    let extra_homes = if state.manager.config().wsl_scan_enabled {
        discover_running_wsl_homes()
    } else {
        Vec::new()
    };
    let _ = refresh_account_quotas_now(&state.manager, extra_homes).await;
    Ok(state.manager.snapshot())
}

#[tauri::command]
pub fn configure_relay(
    state: State<'_, AppSharedState>,
    host: String,
    settings: hud_core::agents::eco::plans_relays::RelaySettings,
) -> Result<HudSnapshot, String> {
    use hud_core::agents::eco::plans_relays::validate_relay_settings;
    if !validate_relay_settings(&host, &settings) {
        return Err(tr!("quota.relay_invalid"));
    }
    state.manager.update_config(|config| {
        config.relay_settings.insert(host, settings);
    });
    Ok(state.manager.snapshot())
}

#[tauri::command]
pub fn resolve_approval(
    state: State<'_, AppSharedState>,
    approval_id: String,
    decision: ApprovalDecision,
) -> bool {
    state.manager.resolve_approval(&approval_id, decision)
}

#[tauri::command]
pub fn set_dock_side(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    side: DockSide,
) -> HudSnapshot {
    let _ = state.manager.set_rail_collapsed(false);
    let cfg = state.manager.update_config(|c| c.dock_side = side);
    position_windows(&app, &cfg, false);
    state.manager.snapshot()
}

#[tauri::command]
pub fn list_monitors() -> Vec<MonitorInfoView> {
    enumerate_monitors()
}

#[tauri::command]
pub fn set_monitor_index(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    index: usize,
) -> HudSnapshot {
    let _ = state.manager.set_rail_collapsed(false);
    let count = enumerate_monitors().len().max(1);
    let safe_idx = index % count;
    let cfg = state.manager.update_config(|c| c.monitor_index = safe_idx);
    position_windows(&app, &cfg, false);
    state.manager.snapshot()
}

#[tauri::command]
pub fn nudge_rail_y(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    delta_y_px: i32,
) -> HudSnapshot {
    let rail_hwnd = app
        .get_webview_window("hud-rail")
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    let cur_cfg = state.manager.config();
    let work = work_area_for_monitor(cur_cfg.monitor_index, rail_hwnd);
    let usable_h = ((work.bottom - work.top) as f64 - 360.0 * work.dpi_scale).max(100.0);
    let delta_ratio = (delta_y_px as f64) / usable_h;
    let cfg = state.manager.update_config(|c| {
        c.rail_y_ratio = snap_rail_y_ratio(c.rail_y_ratio + delta_ratio, c.rail_snap_mode);
    });
    position_windows(&app, &cfg, state.manager.is_rail_collapsed());
    state.manager.snapshot()
}

#[tauri::command]
pub fn set_rail_y_ratio(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    ratio: f64,
) -> HudSnapshot {
    let cfg = state.manager.update_config(|c| {
        c.rail_y_ratio = snap_rail_y_ratio(ratio, c.rail_snap_mode);
    });
    position_windows(&app, &cfg, state.manager.is_rail_collapsed());
    state.manager.snapshot()
}

#[tauri::command]
pub fn snap_rail_anchor(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    anchor: String,
) -> HudSnapshot {
    let ratio = match anchor.as_str() {
        "top" => 0.14,
        "bottom" => 0.78,
        _ => 0.44,
    };
    let _ = state.manager.set_rail_collapsed(false);
    let cfg = state.manager.update_config(|c| {
        c.rail_y_ratio = ratio;
    });
    position_windows(&app, &cfg, false);
    state.manager.snapshot()
}

#[tauri::command]
pub fn set_drawer_visible(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    visible: bool,
) {
    if let Some(drawer) = app.get_webview_window("hud-drawer") {
        if visible {
            let _ = state.manager.set_rail_collapsed(false);
            let cfg = state.manager.config();
            position_windows(&app, &cfg, false);
            let _ = drawer.show();
        } else {
            crate::drawer_focus::hide(&drawer);
        }
    }
}

#[tauri::command]
pub fn set_drawer_pinned(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    pinned: bool,
) -> HudSnapshot {
    if pinned {
        let _ = state.manager.set_rail_collapsed(false);
    }
    let cfg = state.manager.update_config(|c| c.drawer_pinned = pinned);
    if pinned {
        if let Some(drawer) = app.get_webview_window("hud-drawer") {
            position_windows(&app, &cfg, false);
            let _ = drawer.show();
        }
    }
    state.manager.snapshot()
}

#[tauri::command]
pub fn set_hover_state(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    target: String,
    hovered: bool,
) {
    match target.as_str() {
        "rail" => state.rail_hovered.store(hovered, Ordering::Relaxed),
        "drawer" => state.drawer_hovered.store(hovered, Ordering::Relaxed),
        _ => return,
    }
    let gen = state.hover_gen.fetch_add(1, Ordering::Relaxed) + 1;

    if target == "rail" && hovered {
        if state.manager.set_rail_collapsed(false) {
            let cfg = state.manager.config();
            position_windows(&app, &cfg, false);
        }
        let rail_hovered = state.rail_hovered.clone();
        let mgr = state.manager.clone();
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(160)).await;
            if rail_hovered.load(Ordering::Relaxed) {
                if let Some(drawer) = app_handle.get_webview_window("hud-drawer") {
                    if !drawer.is_visible().unwrap_or(false) {
                        let cfg = mgr.config();
                        position_windows(&app_handle, &cfg, false);
                        let _ = drawer.show();
                    }
                }
            }
        });
    } else if !hovered {
        let rail_hovered = state.rail_hovered.clone();
        let drawer_hovered = state.drawer_hovered.clone();
        let hover_gen = state.hover_gen.clone();
        let mgr = state.manager.clone();
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(480)).await;
            while hover_gen.load(Ordering::Relaxed) == gen
                && crate::drawer_focus::is_active(&app_handle)
            {
                tokio::time::sleep(Duration::from_millis(480)).await;
            }
            if hover_gen.load(Ordering::Relaxed) == gen
                && !rail_hovered.load(Ordering::Relaxed)
                && !drawer_hovered.load(Ordering::Relaxed)
            {
                let snap = mgr.snapshot();
                if !snap.config.drawer_pinned && snap.approvals.is_empty() {
                    if let Some(drawer) = app_handle.get_webview_window("hud-drawer") {
                        crate::drawer_focus::hide(&drawer);
                    }
                    if snap.config.rail_auto_hide {
                        tokio::time::sleep(Duration::from_millis(180)).await;
                        if hover_gen.load(Ordering::Relaxed) == gen
                            && !rail_hovered.load(Ordering::Relaxed)
                            && !drawer_hovered.load(Ordering::Relaxed)
                        {
                            let latest = mgr.snapshot();
                            if latest.config.rail_auto_hide
                                && !latest.config.drawer_pinned
                                && latest.approvals.is_empty()
                                && mgr.set_rail_collapsed(true)
                            {
                                position_windows(&app_handle, &latest.config, true);
                            }
                        }
                    }
                }
            }
        });
    }
}

#[tauri::command]
pub fn toggle_dnd(state: State<'_, AppSharedState>) -> bool {
    let cfg = state.manager.update_config(|c| c.dnd = !c.dnd);
    cfg.dnd
}

#[tauri::command]
pub fn update_hud_settings(
    state: State<'_, AppSharedState>,
    sound_enabled: Option<bool>,
    toast_enabled: Option<bool>,
    auto_approve_safe: Option<bool>,
    hide_on_fullscreen: Option<bool>,
    daily_budget_usd: Option<f64>,
    wsl_scan_enabled: Option<bool>,
) -> HudSnapshot {
    let _ = state.manager.update_config(|c| {
        if let Some(v) = sound_enabled {
            c.sound_enabled = v;
        }
        if let Some(v) = toast_enabled {
            c.toast_enabled = v;
        }
        if let Some(v) = auto_approve_safe {
            c.auto_approve_safe = v;
        }
        if let Some(v) = hide_on_fullscreen {
            c.hide_on_fullscreen = v;
        }
        if let Some(v) = daily_budget_usd {
            c.daily_budget_usd = v;
        }
        if let Some(v) = wsl_scan_enabled {
            c.wsl_scan_enabled = v;
        }
    });
    state.manager.snapshot()
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn update_appearance(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    theme: Option<ThemePreset>,
    surface_opacity: Option<f64>,
    motion_level: Option<MotionLevel>,
    glow_mode: Option<GlowMode>,
    glow_warn_pct: Option<u8>,
    glow_danger_pct: Option<u8>,
    rail_auto_hide: Option<bool>,
    rail_snap_mode: Option<RailSnapMode>,
) -> HudSnapshot {
    let cfg = state.manager.update_config(|c| {
        if let Some(v) = theme {
            c.theme = v;
        }
        if let Some(v) = surface_opacity {
            c.surface_opacity = v;
        }
        if let Some(v) = motion_level {
            c.motion_level = v;
        }
        if let Some(v) = glow_mode {
            c.glow_mode = v;
        }
        if let Some(v) = glow_warn_pct {
            c.glow_warn_pct = v;
        }
        if let Some(v) = glow_danger_pct {
            c.glow_danger_pct = v;
        }
        if let Some(v) = rail_auto_hide {
            c.rail_auto_hide = v;
        }
        if let Some(v) = rail_snap_mode {
            c.rail_snap_mode = v;
            c.rail_y_ratio = snap_rail_y_ratio(c.rail_y_ratio, v);
        }
    });

    if !cfg.rail_auto_hide {
        let _ = state.manager.set_rail_collapsed(false);
    }
    position_windows(&app, &cfg, state.manager.is_rail_collapsed());
    state.manager.snapshot()
}

#[tauri::command]
pub fn update_hotkeys(
    state: State<'_, AppSharedState>,
    hotkeys_enabled: Option<bool>,
    hotkey_toggle_drawer: Option<String>,
    hotkey_approve_top: Option<String>,
    hotkey_deny_top: Option<String>,
    hotkey_toggle_dock: Option<String>,
) -> HudSnapshot {
    let cfg = state.manager.update_config(|c| {
        if let Some(v) = hotkeys_enabled {
            c.hotkeys_enabled = v;
        }
        if let Some(v) = hotkey_toggle_drawer {
            c.hotkey_toggle_drawer = v;
        }
        if let Some(v) = hotkey_approve_top {
            c.hotkey_approve_top = v;
        }
        if let Some(v) = hotkey_deny_top {
            c.hotkey_deny_top = v;
        }
        if let Some(v) = hotkey_toggle_dock {
            c.hotkey_toggle_dock = v;
        }
    });

    let statuses = state
        .hotkey_manager
        .apply_bindings(cfg.hotkeys_enabled, bindings_from_config(&cfg));
    state.manager.set_hotkey_statuses(statuses);
    state.manager.snapshot()
}

#[tauri::command]
pub fn revoke_session_rule(
    state: State<'_, AppSharedState>,
    session_id: String,
    tool_name: String,
) -> HudSnapshot {
    state.manager.revoke_session_rule(&session_id, &tool_name)
}

#[tauri::command]
pub fn add_global_allow_tool(
    state: State<'_, AppSharedState>,
    tool_name: String,
) -> HudSnapshot {
    state.manager.add_global_allow_tool(&tool_name)
}

#[tauri::command]
pub fn remove_global_allow_tool(
    state: State<'_, AppSharedState>,
    tool_name: String,
) -> HudSnapshot {
    state.manager.remove_global_allow_tool(&tool_name)
}

#[tauri::command]
pub fn clear_history(state: State<'_, AppSharedState>) -> HudSnapshot {
    state.manager.clear_history()
}

#[tauri::command]
pub fn simulate_usage_record(
    state: State<'_, AppSharedState>,
    agent: AgentKind,
) -> HudSnapshot {
    let now = Utc::now().timestamp_millis();
    let model = registry::descriptor(agent).default_model;

    for (day_back, in_tok, out_tok, cache_tok) in [
        (0i64, 48_000u64, 14_500u64, 120_000u64),
        (1, 32_000, 9_200, 64_000),
        (3, 61_000, 18_400, 95_000),
        (6, 22_000, 7_100, 40_000),
    ] {
        let ts = now - (ChronoDuration::days(day_back)).num_milliseconds();
        let key = format!("sim:{}:{}:{}", agent.cli_arg(), ts, day_back);
        state.manager.record_usage(
            key,
            ts,
            agent,
            format!("sim-{}-usage", agent.cli_arg()),
            "Agent HUD".to_string(),
            model.to_string(),
            in_tok,
            out_tok,
            cache_tok,
            0,
        );
    }

    state.manager.snapshot()
}

#[tauri::command]
pub fn export_ledger_csv(state: State<'_, AppSharedState>) -> Result<String, String> {
    let csv = state.manager.export_ledger_csv();
    let filename = format!("agent-hud-ledger-{}.csv", Local::now().format("%Y%m%d-%H%M%S"));
    let target_dir = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .map(|p| p.join("Downloads"))
        .filter(|p| p.is_dir())
        .or_else(|| {
            std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .map(|p| p.join("agent-hud"))
        })
        .ok_or_else(|| "无法定位导出目录".to_string())?;

    std::fs::create_dir_all(&target_dir).map_err(|e| format!("创建目录失败: {e}"))?;
    let path = target_dir.join(filename);
    std::fs::write(&path, format!("\u{feff}{csv}")).map_err(|e| format!("导出 CSV 失败: {e}"))?;
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
pub fn clear_ledger(state: State<'_, AppSharedState>) -> HudSnapshot {
    state.manager.clear_ledger()
}

#[tauri::command]
pub fn simulate_approval(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    agent: AgentKind,
    high_risk: Option<bool>,
) {
    let is_high = high_risk.unwrap_or(false);
    let session_id = format!("sim-{}-1", agent.cli_arg());
    let (cwd, tool_name, summary, raw_args) = if is_high {
        (
            Some(r"E:\agentgongztai\Agent HUD".to_string()),
            "Bash".to_string(),
            "git push --force origin main".to_string(),
            json!({
                "command": "git push --force origin main",
                "cwd": r"E:\agentgongztai\Agent HUD"
            }),
        )
    } else {
        match agent {
            AgentKind::Codex => (Some(r"E:\agentgongztai\Agent HUD".into()), "Bash".into(), "cargo test --workspace".into(), json!({ "command": "cargo test --workspace" })),
            AgentKind::Antigravity => (Some(r"E:\agentgongztai\Agent HUD".into()), "run_command".into(), "npm run build && cargo check".into(), json!({ "CommandLine": "npm run build && cargo check" })),
            AgentKind::WorkBuddy => (Some(r"C:\Users\Demo\WorkBuddy\weekly-report".into()), "Write".into(), "写入周报汇总 output/report-2026-11.md".into(), json!({ "file_path": r"C:\Users\Demo\WorkBuddy\weekly-report\output\report-2026-11.md" })),
            AgentKind::ClaudeCode => (Some(r"E:\agentgongztai\Agent HUD".into()), "Edit".into(), "更新 crates/hud-core/src/ledger.rs".into(), json!({ "file_path": "crates/hud-core/src/ledger.rs" })),
            AgentKind::Cursor => (Some(r"E:\agentgongztai\Agent HUD".into()), "Shell".into(), "pnpm lint && pnpm test".into(), json!({ "command": "pnpm lint && pnpm test" })),
            AgentKind::GeminiCli => (Some(r"E:\agentgongztai\Agent HUD".into()), "run_shell_command".into(), "pytest tests/unit".into(), json!({ "command": "pytest tests/unit" })),
            AgentKind::OpenCode => (Some(r"E:\agentgongztai\Agent HUD".into()), "bash".into(), "go test ./...".into(), json!({ "command": "go test ./..." })),
            _ => (Some(r"E:\agentgongztai\Agent HUD".into()), "Bash".into(), format!("{} test command", agent.label()), json!({ "command": "cargo test --workspace" })),
        }
    };

    let _rx = state.manager.submit_approval(
        agent,
        session_id,
        cwd,
        None,
        Some(format!("{} · 模拟任务", agent.label())),
        tool_name,
        summary,
        raw_args,
        Some(45),
        SessionSource::Simulated,
    );

    if !state.manager.config().dnd {
        let _ = state.manager.set_rail_collapsed(false);
        if let Some(drawer) = app.get_webview_window("hud-drawer") {
            let cfg = state.manager.config();
            position_windows(&app, &cfg, false);
            let _ = drawer.show();
        }
    }
}

#[tauri::command]
pub fn simulate_session_event(
    state: State<'_, AppSharedState>,
    agent: AgentKind,
    status: SessionStatus,
) {
    let session_id = format!("sim-{}-1", agent.cli_arg());
    let activity = match status {
        SessionStatus::Running => format!("{} 正在分析代码并执行工具...", agent.label()),
        SessionStatus::WaitingInput => format!("{} 等待你的下一条指令", agent.label()),
        SessionStatus::Done => format!("{} 本轮任务已完成", agent.label()),
        SessionStatus::Error => format!("{} 执行出现异常", agent.label()),
        SessionStatus::Idle => format!("{} 空闲中", agent.label()),
        SessionStatus::WaitingApproval => format!("{} 等待审批", agent.label()),
    };

    state.manager.handle_lifecycle_event(
        agent,
        session_id,
        "SimulatedEvent",
        Some(r"E:\agentgongztai\Agent HUD".to_string()),
        None,
        Some(format!("{} · 模拟会话", agent.label())),
        None,
        Some(activity),
        Some(status),
        SessionSource::Simulated,
    );
}

#[tauri::command]
pub fn get_hook_configs(state: State<'_, AppSharedState>) -> Vec<HookConfigStatus> {
    let exe = state
        .hook_exe_path
        .as_deref()
        .unwrap_or("agent-hud-hook.exe");
    hooks_config::inspect_hook_configs(exe)
}

#[tauri::command]
pub fn install_hook_config(
    state: State<'_, AppSharedState>,
    agent: AgentKind,
) -> Result<HookConfigStatus, String> {
    let exe = state
        .hook_exe_path
        .as_deref()
        .unwrap_or("agent-hud-hook.exe");
    hooks_config::install_hook_config(agent, exe)
}

#[tauri::command]
pub fn uninstall_hook_config(
    state: State<'_, AppSharedState>,
    agent: AgentKind,
) -> Result<HookConfigStatus, String> {
    let exe = state
        .hook_exe_path
        .as_deref()
        .unwrap_or("agent-hud-hook.exe");
    hooks_config::uninstall_hook_config(agent, exe)
}

#[tauri::command]
pub async fn get_health_diagnostics(
    state: State<'_, AppSharedState>,
) -> Result<HealthDiagnostics, String> {
    let exe = state
        .hook_exe_path
        .clone()
        .unwrap_or_else(|| "agent-hud-hook.exe".to_string());
    let hook_exe_exists = Path::new(&exe).is_file();
    let agents = hooks_config::inspect_hook_configs(&exe);

    let pipe_name = state.manager.pipe_name().to_string();
    let start = Instant::now();
    let ping_res = send_ipc_request(
        &pipe_name,
        &IpcRequest::Ping,
        Duration::from_millis(400),
        Duration::from_millis(600),
    )
    .await;

    let (pipe_alive, pipe_latency_ms) = match ping_res {
        Ok(IpcResponse::Pong { .. }) => (true, Some(start.elapsed().as_millis() as u64)),
        _ => (false, None),
    };

    let bound_port = *state.http_bridge_port.lock().unwrap();
    let bound_token = state.http_bridge_token.lock().unwrap().clone();
    let http_bridge_url = bound_port.map(|p| format!("http://127.0.0.1:{p}"));
    let http_bridge_alive = match (bound_port, bound_token.as_deref()) {
        (Some(p), Some(t)) => check_http_bridge_health(p, t).await,
        _ => false,
    };

    let wsl_distros = list_running_wsl_distros();

    Ok(HealthDiagnostics {
        pipe_name,
        pipe_alive,
        pipe_latency_ms,
        hook_exe_path: state.hook_exe_path.clone(),
        hook_exe_exists,
        http_bridge_alive,
        http_bridge_url,
        wsl_distros,
        agents,
        webview_recoveries: state.recovery_tracker.count(),
        autostart_enabled: autostart::is_enabled(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

#[tauri::command]
pub async fn run_e2e_hook_test(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    agent: AgentKind,
) -> Result<E2eHookTestResult, String> {
    let exe = state
        .hook_exe_path
        .clone()
        .ok_or_else(|| "未找到 agent-hud-hook.exe 路径".to_string())?;
    if !Path::new(&exe).is_file() {
        return Err(format!("找不到 Hook 可执行文件: {exe}"));
    }

    let payload = match agent {
        AgentKind::Antigravity => json!({
            "conversationId": "e2e-antigravity",
            "hookEventName": "PreToolUse",
            "cwd": r"E:\agentgongztai\Agent HUD",
            "toolCall": {
                "name": "run_command",
                "args": { "CommandLine": "echo agent-hud-e2e-ok" }
            }
        }),
        AgentKind::Codex => json!({
            "session_id": "e2e-codex",
            "turn_id": "e2e-turn",
            "approvals_reviewer": "user",
            "hook_event_name": "PermissionRequest",
            "cwd": r"E:\agentgongztai\Agent HUD",
            "tool_name": "Bash",
            "tool_input": { "command": "echo agent-hud-e2e-ok" }
        }),
        AgentKind::ClaudeCode => json!({
            "session_id": "e2e-claude",
            "hook_event_name": "PermissionRequest",
            "cwd": r"E:\agentgongztai\Agent HUD",
            "tool_name": "Bash",
            "tool_input": { "command": "echo agent-hud-e2e-ok" }
        }),
        AgentKind::Cursor => json!({
            "conversation_id": "e2e-cursor",
            "hook_event_name": "PreToolUse",
            "workspace_roots": [r"E:\agentgongztai\Agent HUD"],
            "command": "echo agent-hud-e2e-ok"
        }),
        _ => json!({
            "session_id": format!("e2e-{}", agent.cli_arg()),
            "hook_event_name": "PreToolUse",
            "cwd": r"E:\agentgongztai\Agent HUD",
            "tool_name": "Bash",
            "tool_input": { "command": "echo agent-hud-e2e-ok" }
        }),
    };

    let _ = state.manager.set_rail_collapsed(false);
    if let Some(drawer) = app.get_webview_window("hud-drawer") {
        let cfg = state.manager.config();
        position_windows(&app, &cfg, false);
        let _ = drawer.show();
    }

    let start = Instant::now();
    let mut cmd = tokio::process::Command::new(&exe);
    configure_no_window_tokio(&mut cmd);
    cmd.args([
        "--agent",
        agent.cli_arg(),
        "--mode",
        "approve",
        "--timeout-secs",
        "30",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("拉起 agent-hud-hook.exe 失败: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let bytes = payload.to_string();
        stdin
            .write_all(bytes.as_bytes())
            .await
            .map_err(|e| format!("写入 stdin 失败: {e}"))?;
        let _ = stdin.shutdown().await;
    }

    let output = tokio::time::timeout(Duration::from_secs(35), child.wait_with_output())
        .await
        .map_err(|_| "E2E Hook 自检等待超时".to_string())?
        .map_err(|e| format!("读取 Hook 输出失败: {e}"))?;

    let elapsed_ms = start.elapsed().as_millis() as u64;
    let exit_code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let passed = exit_code == 0
        && (!stdout.is_empty() || matches!(agent, AgentKind::Codex | AgentKind::ClaudeCode));

    Ok(E2eHookTestResult {
        agent,
        exit_code,
        stdout,
        stderr,
        elapsed_ms,
        passed,
    })
}

#[tauri::command]
pub fn set_language(state: State<'_, AppSharedState>, language: String) -> HudSnapshot {
    let normalized = match language.trim() {
        "zh-CN" | "en" | "ja" => language.trim().to_string(),
        _ => "system".to_string(),
    };
    hud_l10n::set_language_setting(&normalized);
    let _ = state.manager.update_config(|c| c.language = normalized);
    state.manager.snapshot()
}

#[tauri::command]
pub fn get_autostart_status() -> bool {
    autostart::is_enabled()
}

#[tauri::command]
pub fn set_autostart(enabled: bool) -> Result<bool, String> {
    autostart::set_enabled(enabled)?;
    Ok(autostart::is_enabled())
}

#[tauri::command]
pub fn test_toast_notification() {
    show_windows_toast(&tr!("toast.test_title"), &tr!("toast.test_body"));
}

#[tauri::command]
pub fn reposition_windows(app: AppHandle, state: State<'_, AppSharedState>) {
    let cfg = state.manager.config();
    position_windows(&app, &cfg, state.manager.is_rail_collapsed());
}
