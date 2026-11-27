mod agent_tools;
mod account_actions;
mod commands;
mod drawer_focus;
mod hud_design;
mod inspector;
mod local_services;
pub mod mcp;
mod recovery;

#[cfg(test)]
mod test_support;

use hud_core::{
    state::IpcAction,
    watchers::{start_watchers, WslHomesProbeFn},
    AgentKind, ApprovalDecision, DockSide, HotkeyAction, HudConfig, HudStateManager, IpcResponse,
    NotifyKind, SessionSource, SessionStatus,
};
use hud_l10n::tr;
use hud_platform_win::{
    codex_ipc::start_codex_desktop_ipc,
    hotkey::HotkeyManager,
    instance::{claim as claim_instance, hand_over as hand_over_instance, Claim, InstanceRunning},
    ipc::{default_data_dir, default_ipc_pipe_name, start_pipe_server, PipeServerHandle},
    jump_back::detect_agent_processes,
    locale::system_language_tag,
    notify::show_windows_toast,
    window::{
        apply_hud_window_style, compute_dock_positions, enumerate_monitors, is_fullscreen_busy,
        work_area_for_monitor,
    },
    wsl::discover_running_wsl_homes,
};
use recovery::{watch_window, RecoveryTracker};
use serde_json::json;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, AtomicU64},
    Arc, Mutex,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, PhysicalPosition,
};

pub struct AppSharedState {
    pub manager: HudStateManager,
    pub hook_exe_path: Option<String>,
    pub rail_hovered: Arc<AtomicBool>,
    pub drawer_hovered: Arc<AtomicBool>,
    pub hover_gen: Arc<AtomicU64>,
    pub http_bridge_port: Arc<Mutex<Option<u16>>>,
    pub http_bridge_token: Arc<Mutex<Option<String>>>,
    pub hotkey_manager: Arc<HotkeyManager>,
    pub recovery_tracker: RecoveryTracker,
    pub _pipe_server: Mutex<Option<PipeServerHandle>>,
    pub _instance_running: Mutex<Option<InstanceRunning>>,
}

pub fn bindings_from_config(cfg: &HudConfig) -> Vec<(HotkeyAction, String)> {
    vec![
        (HotkeyAction::ToggleDrawer, cfg.hotkey_toggle_drawer.clone()),
        (HotkeyAction::ApproveTop, cfg.hotkey_approve_top.clone()),
        (HotkeyAction::DenyTop, cfg.hotkey_deny_top.clone()),
        (HotkeyAction::ToggleDock, cfg.hotkey_toggle_dock.clone()),
        (HotkeyAction::CaptureClipboard, "Alt+Shift+V".into()),
    ]
}

pub fn position_windows(app: &AppHandle, config: &HudConfig, rail_collapsed: bool) {
    let rail_hwnd = app
        .get_webview_window("hud-rail")
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    let work = work_area_for_monitor(config.monitor_index, rail_hwnd);
    let pos = compute_dock_positions(
        work,
        config.dock_side,
        config.rail_y_ratio,
        56.0,
        340.0,
        416.0,
        580.0,
        rail_collapsed,
    );

    if let Some(rail) = app.get_webview_window("hud-rail") {
        let _ = rail.set_position(PhysicalPosition::new(pos.rail_x, pos.rail_y));
    }
    if let Some(drawer) = app.get_webview_window("hud-drawer") {
        let _ = drawer.set_position(PhysicalPosition::new(pos.drawer_x, pos.drawer_y));
    }
}

fn resolve_config_path() -> Option<PathBuf> {
    Some(default_data_dir().join("config.json"))
}

fn resolve_hook_exe_path() -> Option<String> {
    let current = std::env::current_exe().ok()?;
    let sibling = current.parent()?.join("agent-hud-hook.exe");
    Some(sibling.to_string_lossy().to_string())
}

fn toggle_drawer(app: &AppHandle, manager: &HudStateManager) {
    if let Some(drawer) = app.get_webview_window("hud-drawer") {
        let visible = drawer.is_visible().unwrap_or(false);
        if visible {
            drawer_focus::hide(&drawer);
        } else {
            let _ = manager.set_rail_collapsed(false);
            let cfg = manager.config();
            position_windows(app, &cfg, false);
            let _ = drawer.show();
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let lock_path = default_data_dir().join("instance.lock");
    let acquired_lock = match claim_instance(&lock_path) {
        Claim::Acquired(lock) => Some(lock),
        Claim::Held => {
            let _ = hand_over_instance(&lock_path);
            return;
        }
        Claim::Unavailable(err) => {
            tracing::warn!("Single-instance lock unavailable ({err}); continuing fail-open");
            None
        }
    };

    tauri::Builder::default()
        .setup(move |app| {
            let cfg_path = resolve_config_path();
            let cfg_dir = cfg_path.as_deref().and_then(|p| p.parent()).map(PathBuf::from);
            let hook_exe_path = resolve_hook_exe_path();
            let pipe_name = default_ipc_pipe_name();
            let manager = HudStateManager::new(cfg_path, hook_exe_path.clone(), pipe_name.clone());

            let http_bridge_port = Arc::new(Mutex::new(None));
            let http_bridge_token = Arc::new(Mutex::new(None));

            let init_cfg = manager.config();
            hud_l10n::set_system_language_tag(&system_language_tag());
            hud_l10n::set_language_setting(&init_cfg.language);

            let recovery_tracker = RecoveryTracker::default();

            let app_handover = app.handle().clone();
            let mgr_handover = manager.clone();
            let instance_running = acquired_lock.map(|lock| {
                lock.listen(Arc::new(move || {
                    let _ = mgr_handover.set_rail_collapsed(false);
                    let cfg = mgr_handover.config();
                    position_windows(&app_handover, &cfg, false);
                    if let Some(rail) = app_handover.get_webview_window("hud-rail") {
                        let _ = rail.show();
                    }
                    if let Some(drawer) = app_handover.get_webview_window("hud-drawer") {
                        let _ = drawer.show();
                    }
                    let _ = app_handover.emit("hud://toast", tr!("instance.brought_forward"));
                }))
            });

            // Global Hotkey Manager
            let app_hk = app.handle().clone();
            let mgr_hk = manager.clone();
            let hotkey_manager = Arc::new(HotkeyManager::start(move |action| match action {
                HotkeyAction::CaptureClipboard => inspector::clipboard::shortcut(app_hk.clone()),
                HotkeyAction::ToggleDrawer => {
                    toggle_drawer(&app_hk, &mgr_hk);
                }
                HotkeyAction::ApproveTop => match mgr_hk.resolve_top_approval_via_hotkey(true) {
                    Ok(summary) => {
                        let _ = app_hk.emit("hud://toast", tr!("hotkey.approved", summary = summary));
                    }
                    Err(msg) => {
                        let _ = mgr_hk.set_rail_collapsed(false);
                        let cfg = mgr_hk.config();
                        position_windows(&app_hk, &cfg, false);
                        if let Some(drawer) = app_hk.get_webview_window("hud-drawer") {
                            let _ = drawer.show();
                        }
                        let _ = app_hk.emit("hud://toast", &msg);
                        if cfg.toast_enabled && !cfg.dnd {
                            show_windows_toast(&tr!("hotkey.security_block_title"), &msg);
                        }
                    }
                },
                HotkeyAction::DenyTop => match mgr_hk.resolve_top_approval_via_hotkey(false) {
                    Ok(summary) => {
                        let _ = app_hk.emit("hud://toast", tr!("hotkey.denied", summary = summary));
                    }
                    Err(msg) => {
                        let _ = app_hk.emit("hud://toast", &msg);
                    }
                },
                HotkeyAction::ToggleDock => {
                    let _ = mgr_hk.set_rail_collapsed(false);
                    let cfg = mgr_hk.update_config(|c| {
                        c.dock_side = match c.dock_side {
                            DockSide::Left => DockSide::Right,
                            DockSide::Right => DockSide::Left,
                        };
                    });
                    position_windows(&app_hk, &cfg, false);
                }
            }));

            let init_hk_statuses =
                hotkey_manager.apply_bindings(init_cfg.hotkeys_enabled, bindings_from_config(&init_cfg));
            manager.set_hotkey_statuses(init_hk_statuses);

            let shared = AppSharedState {
                manager: manager.clone(),
                hook_exe_path,
                rail_hovered: Arc::new(AtomicBool::new(false)),
                drawer_hovered: Arc::new(AtomicBool::new(false)),
                hover_gen: Arc::new(AtomicU64::new(0)),
                http_bridge_port: Arc::clone(&http_bridge_port),
                http_bridge_token: Arc::clone(&http_bridge_token),
                hotkey_manager,
                recovery_tracker: recovery_tracker.clone(),
                _pipe_server: Mutex::new(None),
                _instance_running: Mutex::new(instance_running),
            };
            app.manage(shared);

            for label in ["hud-rail", "hud-drawer"] {
                if let Some(win) = app.get_webview_window(label) {
                    if let Ok(hwnd) = win.hwnd() {
                        apply_hud_window_style(hwnd.0 as isize);
                    }
                    if label == "hud-drawer" {
                        drawer_focus::install(&win);
                    }
                    watch_window(
                        app.handle(),
                        &win,
                        label,
                        manager.clone(),
                        recovery_tracker.clone(),
                    );
                }
            }

            let init_collapsed = init_cfg.rail_auto_hide && !init_cfg.drawer_pinned;
            let _ = manager.set_rail_collapsed(init_collapsed);
            position_windows(app.handle(), &init_cfg, init_collapsed);
            if init_cfg.drawer_pinned {
                if let Some(drawer) = app.get_webview_window("hud-drawer") {
                    let _ = drawer.show();
                }
            }

            // System Tray
            let toggle_item = MenuItem::with_id(app, "toggle", tr!("tray.toggle_drawer"), true, None::<&str>)?;
            let dock_left = MenuItem::with_id(app, "dock_left", tr!("tray.dock_left"), true, None::<&str>)?;
            let dock_right = MenuItem::with_id(app, "dock_right", tr!("tray.dock_right"), true, None::<&str>)?;
            let next_mon = MenuItem::with_id(app, "next_monitor", tr!("tray.next_monitor"), true, None::<&str>)?;
            let sim_item = MenuItem::with_id(app, "sim_agy", tr!("tray.sim_agy"), true, None::<&str>)?;
            let repo_item = MenuItem::with_id(app, "reposition", tr!("tray.reposition"), true, None::<&str>)?;
            let dnd_item = MenuItem::with_id(app, "dnd", tr!("tray.dnd"), true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", tr!("tray.quit"), true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&toggle_item, &dock_left, &dock_right, &next_mon, &sim_item, &repo_item, &dnd_item, &quit_item])?;

            let mgr_tray_menu = manager.clone();
            let mgr_tray_click = manager.clone();
            TrayIconBuilder::with_id("main-tray")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Agent HUD · 37 Agents & 30d Ledger")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "toggle" => toggle_drawer(app, &mgr_tray_menu),
                    "dock_left" => {
                        let _ = mgr_tray_menu.set_rail_collapsed(false);
                        let cfg = mgr_tray_menu.update_config(|c| c.dock_side = DockSide::Left);
                        position_windows(app, &cfg, false);
                    }
                    "dock_right" => {
                        let _ = mgr_tray_menu.set_rail_collapsed(false);
                        let cfg = mgr_tray_menu.update_config(|c| c.dock_side = DockSide::Right);
                        position_windows(app, &cfg, false);
                    }
                    "next_monitor" => {
                        let _ = mgr_tray_menu.set_rail_collapsed(false);
                        let count = enumerate_monitors().len().max(1);
                        let cfg = mgr_tray_menu.update_config(|c| {
                            c.monitor_index = (c.monitor_index + 1) % count;
                        });
                        position_windows(app, &cfg, false);
                    }
                    "reposition" => {
                        let _ = mgr_tray_menu.set_rail_collapsed(false);
                        let cfg = mgr_tray_menu.update_config(|c| c.rail_y_ratio = 0.42);
                        position_windows(app, &cfg, false);
                    }
                    "sim_agy" => {
                        std::mem::drop(mgr_tray_menu.submit_approval(
                            AgentKind::Antigravity,
                            "sim-antigravity-tray".to_string(),
                            Some(r"E:\agentgongztai\Agent HUD".to_string()),
                            None,
                            Some(tr!("session.tray_test")),
                            "run_command".to_string(),
                            "cargo test --workspace".to_string(),
                            json!({"CommandLine": "cargo test --workspace"}),
                            Some(45),
                            SessionSource::Simulated,
                        ));
                        if !mgr_tray_menu.config().dnd {
                            let _ = mgr_tray_menu.set_rail_collapsed(false);
                            if let Some(drawer) = app.get_webview_window("hud-drawer") {
                                let cfg = mgr_tray_menu.config();
                                position_windows(app, &cfg, false);
                                let _ = drawer.show();
                            }
                        }
                    }
                    "dnd" => {
                        let _ = mgr_tray_menu.update_config(|c| c.dnd = !c.dnd);
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(move |tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_drawer(tray.app_handle(), &mgr_tray_click);
                    }
                })
                .build(app)?;

            // Snapshot broadcast -> Tauri events, tray tooltip, and attention cards.
            let app_handle = app.handle().clone();
            let mgr_sub = manager.clone();
            let mut rx = manager.subscribe();
            tauri::async_runtime::spawn(async move {
                let mut prev_approval_count = 0usize;
                let mut previous_replies = std::collections::HashSet::new();
                while let Ok(snapshot) = rx.recv().await {
                    let cur_count = snapshot.approvals.len();
                    let replies = snapshot.sessions.iter().filter_map(|session| {
                        session.reply_preview.as_ref().filter(|reply| !reply.dismissed)
                            .map(|reply| reply.id.clone())
                    }).collect::<std::collections::HashSet<_>>();
                    let new_reply = replies.iter().any(|id| !previous_replies.contains(id));
                    previous_replies = replies;
                    if (cur_count > 0 || snapshot.config.drawer_pinned) && snapshot.rail_collapsed {
                        let _ = mgr_sub.set_rail_collapsed(false);
                        position_windows(&app_handle, &snapshot.config, false);
                    }

                    if (cur_count > prev_approval_count || new_reply)
                        && !snapshot.config.dnd
                        && !(snapshot.config.hide_on_fullscreen && is_fullscreen_busy())
                    {
                        let _ = mgr_sub.set_rail_collapsed(false);
                        if let Some(drawer) = app_handle.get_webview_window("hud-drawer") {
                            let cfg = mgr_sub.config();
                            position_windows(&app_handle, &cfg, false);
                            let _ = drawer.show();
                        }
                    }
                    prev_approval_count = cur_count;

                    if let Some(tray) = app_handle.tray_by_id("main-tray") {
                        let running = snapshot
                            .sessions
                            .iter()
                            .filter(|s| s.status == SessionStatus::Running)
                            .count();
                        let cost_str = format!("{:.2}", snapshot.usage.today_cost_usd);
                        let tooltip = if snapshot.config.dnd {
                            tr!(
                                "tray.tooltip_dnd",
                                running = running,
                                pending = cur_count,
                                cost = cost_str
                            )
                        } else {
                            tr!(
                                "tray.tooltip",
                                running = running,
                                pending = cur_count,
                                cost = cost_str
                            )
                        };
                        let _ = tray.set_tooltip(Some(&tooltip));
                    }

                    let _ = app_handle.emit("hud://snapshot", &snapshot);
                }
            });

            // Notification broadcast -> Frontend chimes & native Windows Toast
            let app_notify = app.handle().clone();
            let mgr_notify = manager.clone();
            let mut notify_rx = manager.subscribe_notifications();
            tauri::async_runtime::spawn(async move {
                while let Ok(ev) = notify_rx.recv().await {
                    let _ = app_notify.emit("hud://notify", &ev);

                    let cfg = mgr_notify.config();
                    if cfg.toast_enabled
                        && !cfg.dnd
                        && !(cfg.hide_on_fullscreen && is_fullscreen_busy())
                    {
                        let drawer_visible = app_notify
                            .get_webview_window("hud-drawer")
                            .and_then(|w| w.is_visible().ok())
                            .unwrap_or(false);
                        if ev.high_risk
                            || !drawer_visible
                            || ev.kind != NotifyKind::ApprovalRequested
                        {
                            show_windows_toast(&ev.title, &ev.body);
                        }
                    }
                }
            });

            // Fullscreen auto-hide watcher
            let app_fs = app.handle().clone();
            let mgr_fs = manager.clone();
            tauri::async_runtime::spawn(async move {
                let mut hidden_by_fullscreen = false;
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    let cfg = mgr_fs.config();
                    let busy = cfg.hide_on_fullscreen && is_fullscreen_busy();
                    if busy && !hidden_by_fullscreen {
                        if let Some(rail) = app_fs.get_webview_window("hud-rail") {
                            let _ = rail.hide();
                        }
                        if let Some(drawer) = app_fs.get_webview_window("hud-drawer") {
                            drawer_focus::hide(&drawer);
                        }
                        hidden_by_fullscreen = true;
                    } else if !busy && hidden_by_fullscreen {
                        position_windows(&app_fs, &cfg, mgr_fs.is_rail_collapsed());
                        if let Some(rail) = app_fs.get_webview_window("hud-rail") {
                            let _ = rail.show();
                        }
                        let snap = mgr_fs.snapshot();
                        if cfg.drawer_pinned || !snap.approvals.is_empty() {
                            if let Some(drawer) = app_fs.get_webview_window("hud-drawer") {
                                let _ = drawer.show();
                            }
                        }
                        hidden_by_fullscreen = false;
                    }
                }
            });

            // Named Pipe IPC server (SID-scoped + DACL protected)
            let mgr_ipc = manager.clone();
            let app_pipe = app.handle().clone();
            let pipe_bind_name = pipe_name.clone();
            tauri::async_runtime::spawn(async move {
                match start_pipe_server(pipe_bind_name, move |req| {
                    let mgr = mgr_ipc.clone();
                    async move {
                        match mgr.handle_ipc_request(req) {
                            IpcAction::Immediate(resp) => resp,
                            IpcAction::AwaitApproval(rx) => {
                                let decision = rx.await.unwrap_or(ApprovalDecision::Fallback);
                                IpcResponse::ApprovalResult { decision }
                            }
                        }
                    }
                }) {
                    Ok(handle) => {
                        if let Some(shared) = app_pipe.try_state::<AppSharedState>() {
                            *shared._pipe_server.lock().unwrap() = Some(handle);
                        }
                    }
                    Err(err) => {
                        tracing::error!("Failed starting named pipe server: {err}");
                    }
                }
            });

            local_services::start_wsl_bridge(&app.state(), &init_cfg, cfg_dir.as_deref());
            account_actions::initialize(app.handle(), &manager, cfg_dir.as_deref());
            agent_tools::start(app.handle(), manager.clone(), cfg_dir.unwrap_or_else(default_data_dir));
            inspector::clipboard::start(app.handle().clone(), manager.clone());

            // Background log/process/quota watchers (37 agents + optional WSL2 scan)
            let mgr_watch = manager.clone();
            tauri::async_runtime::spawn(async move {
                let probe: Arc<dyn Fn() -> Vec<(AgentKind, u32, String)> + Send + Sync> =
                    Arc::new(detect_agent_processes);
                let wsl_probe: WslHomesProbeFn = Arc::new(discover_running_wsl_homes);
                start_watchers(mgr_watch, probe, wsl_probe);
            });

            // Codex Desktop native Windows Named Pipe IPC bridge
            tauri::async_runtime::spawn(async move {
                start_codex_desktop_ipc(manager);
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            agent_tools::agent_tools_status,
            agent_tools::set_agent_messaging,
            agent_tools::prepare_claude_messaging,
            agent_tools::prepare_delivery_addon,
            agent_tools::agent_tool_sessions,
            agent_tools::agent_tool_messages,
            hud_design::get_hud_design,
            hud_design::set_hud_design_enabled,
            hud_design::resolve_hud_design,
            hud_design::hud_capture_ready,
            inspector::inspector_info,
            inspector::inspector_draft,
            inspector::discard_inspector_draft,
            inspector::send_inspector_message,
            inspector::clipboard::clipboard_offer,
            inspector::clipboard::capture_clipboard,
            inspector::clipboard::set_clipboard_watch,
            account_actions::save_manual_relay,
            account_actions::remove_manual_relay,
            account_actions::sign_in::open_account_sign_in,
            commands::get_snapshot,
            commands::refresh_account_quotas,
            commands::configure_relay,
            commands::resolve_approval,
            commands::interaction::dismiss_reply_preview,
            commands::interaction::jump_to_session_cmd,
            commands::set_dock_side,
            commands::nudge_rail_y,
            commands::set_rail_y_ratio,
            commands::snap_rail_anchor,
            commands::set_drawer_visible,
            drawer_focus::set_drawer_input_focus,
            commands::set_drawer_pinned,
            commands::set_hover_state,
            commands::toggle_dnd,
            commands::update_hud_settings,
            commands::update_appearance,
            commands::update_hotkeys,
            commands::set_language,
            commands::get_autostart_status,
            commands::set_autostart,
            commands::list_monitors,
            commands::set_monitor_index,
            commands::revoke_session_rule,
            commands::add_global_allow_tool,
            commands::remove_global_allow_tool,
            commands::clear_history,
            commands::simulate_usage_record,
            commands::export_ledger_csv,
            commands::clear_ledger,
            commands::simulate_approval,
            commands::simulate_session_event,
            commands::get_hook_configs,
            commands::install_hook_config,
            commands::uninstall_hook_config,
            commands::get_health_diagnostics,
            commands::run_e2e_hook_test,
            commands::test_toast_notification,
            commands::reposition_windows,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
