mod agent_tools;
mod account_actions;
mod commands;
mod drawer_focus;
mod hud_design;
mod hud_input;
mod hud_screens;
mod inspector;
mod local_services;
mod snapshot_stream;
pub mod mcp;
mod recovery;
mod standalone_windows;
mod surface_watch;

#[cfg(test)]
mod test_support;

use hud_core::{
    state::IpcAction,
    watchers::{start_watchers, WslHomesProbeFn},
    AgentKind, ApprovalDecision, DockSide, HotkeyAction, HudConfig, HudStateManager, IpcResponse,
    NotifyKind, SessionSource,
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
    window::{apply_hud_window_style, enumerate_monitors, is_fullscreen_busy},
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
    AppHandle, Emitter, Manager,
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
    // Fixed-canvas HUD: the collapse flag never moves a window — the rail
    // renders its peek pill inside the same frame. Every call simply places
    // all surfaces at their screens' expanded frames.
    hud_screens::position_windows_legacy(app, config, rail_collapsed)
}

fn resolve_config_path() -> Option<PathBuf> {
    Some(default_data_dir().join("config.json"))
}

fn resolve_hook_exe_path() -> Option<String> {
    Some(hud_core::clients::resolve_hook_exe().to_string_lossy().to_string())
}

fn toggle_drawer(app: &AppHandle, manager: &HudStateManager) {
    // The drawer is the target screen's in-canvas panel now.
    let Some(screen) = manager.screens().into_iter().find(|s| s.is_target) else {
        return;
    };
    if screen.drawer_open {
        drawer_focus::release_screen(app, &screen.window_label);
        let _ = manager.set_screen_drawer_open(&screen.screen_id, false);
    } else {
        let _ = manager.set_rail_collapsed(false);
        let cfg = manager.config();
        position_windows(app, &cfg, false);
        let _ = manager.set_screen_drawer_open(&screen.screen_id, true);
        if let Some(win) = app.get_webview_window(&screen.window_label) {
            let _ = win.show();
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
                    if let Some(screen) = mgr_handover.screens().into_iter().find(|s| s.is_target) {
                        let _ = mgr_handover.set_screen_drawer_open(&screen.screen_id, true);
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
                        if let Some(screen) = mgr_hk.screens().into_iter().find(|s| s.is_target) {
                            let _ = mgr_hk.set_screen_drawer_open(&screen.screen_id, true);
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
                        c.dock_side = c.dock_side.next();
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

            if let Some(win) = app.get_webview_window("hud-rail") {
                if let Ok(hwnd) = win.hwnd() {
                    apply_hud_window_style(hwnd.0 as isize);
                }
                drawer_focus::install(&win);
                watch_window(
                    app.handle(),
                    &win,
                    "hud-rail",
                    manager.clone(),
                    recovery_tracker.clone(),
                );
            }

            let init_collapsed = init_cfg.rail_auto_hide && !init_cfg.drawer_pinned;
            let _ = manager.set_rail_collapsed(init_collapsed);
            hud_screens::reconcile(app.handle(), &manager);
            hud_screens::position_all(app.handle());
            if !(init_cfg.hide_on_fullscreen && is_fullscreen_busy()) {
                if let Some(win) = app.get_webview_window("hud-rail") {
                    let _ = win.show();
                }
            }
            if init_cfg.drawer_pinned {
                if let Some(screen) = manager.screens().into_iter().find(|s| s.is_target) {
                    let _ = manager.set_screen_drawer_open(&screen.screen_id, true);
                }
            }

            // Native input ownership for the fixed transparent canvases.
            app.manage(hud_input::HudInput::default());

            // System Tray
            let toggle_item = MenuItem::with_id(app, "toggle", tr!("tray.toggle_drawer"), true, None::<&str>)?;
            let settings_item = MenuItem::with_id(app, "open_settings", standalone_windows::tr_or("tray.open_settings", "drawer.tab_rules"), true, None::<&str>)?;
            let stats_item = MenuItem::with_id(app, "open_statistics", standalone_windows::tr_or("tray.open_statistics", "ledger.analytics"), true, None::<&str>)?;
            let dock_left = MenuItem::with_id(app, "dock_left", tr!("tray.dock_left"), true, None::<&str>)?;
            let dock_right = MenuItem::with_id(app, "dock_right", tr!("tray.dock_right"), true, None::<&str>)?;
            let next_mon = MenuItem::with_id(app, "next_monitor", tr!("tray.next_monitor"), true, None::<&str>)?;
            let sim_item = MenuItem::with_id(app, "sim_agy", tr!("tray.sim_agy"), true, None::<&str>)?;
            let repo_item = MenuItem::with_id(app, "reposition", tr!("tray.reposition"), true, None::<&str>)?;
            let dnd_item = MenuItem::with_id(app, "dnd", tr!("tray.dnd"), true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", tr!("tray.quit"), true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&toggle_item, &settings_item, &stats_item, &dock_left, &dock_right, &next_mon, &sim_item, &repo_item, &dnd_item, &quit_item])?;

            let mgr_tray_menu = manager.clone();
            let mgr_tray_click = manager.clone();
            TrayIconBuilder::with_id("main-tray")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Agent HUD · 48 Agents & 30d Ledger")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "toggle" => toggle_drawer(app, &mgr_tray_menu),
                    "open_settings" => standalone_windows::spawn_open_settings(app.clone(), None),
                    "open_statistics" => standalone_windows::spawn_open_statistics(app.clone(), None),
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
                        let monitors = enumerate_monitors();
                        let count = monitors.len().max(1);
                        let next = (monitors.iter().position(|m| {
                            Some(&m.screen_id) == mgr_tray_menu.config().screen_id.as_ref()
                        }).unwrap_or(0) + 1)
                            % count;
                        let screen_id = monitors.get(next).map(|m| m.screen_id.clone());
                        let cfg = mgr_tray_menu.update_config(|c| {
                            c.monitor_index = next;
                            c.screen_id = screen_id;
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
                            let cfg = mgr_tray_menu.config();
                            position_windows(app, &cfg, false);
                            if let Some(screen) =
                                mgr_tray_menu.screens().into_iter().find(|s| s.is_target)
                            {
                                let _ =
                                    mgr_tray_menu.set_screen_drawer_open(&screen.screen_id, true);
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
            let rx = manager.subscribe();
            snapshot_stream::spawn_forwarder(app_handle, mgr_sub, rx, position_windows, is_fullscreen_busy);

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
                        let drawer_visible = mgr_notify.screens().iter().any(|s| s.drawer_open);
                        if ev.high_risk
                            || !drawer_visible
                            || ev.kind != NotifyKind::ApprovalRequested
                        {
                            show_windows_toast(&ev.title, &ev.body);
                        }
                    }
                }
            });

            surface_watch::spawn_display_watcher(app.handle().clone(), manager.clone());
            surface_watch::spawn_fullscreen_watcher(app.handle().clone(), manager.clone());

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
            agent_tools::get_messaging_preferences,
            agent_tools::update_messaging_preferences,
            agent_tools::mcp_client_setup,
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
            commands::screens::set_dock_side,
            commands::screens::nudge_rail_y,
            commands::screens::set_rail_y_ratio,
            commands::screens::snap_rail_anchor,
            commands::screens::set_drawer_visible,
            drawer_focus::set_drawer_input_focus,
            commands::screens::set_drawer_pinned,
            commands::screens::set_hover_state,
            commands::toggle_dnd,
            commands::update_hud_settings,
            commands::clients::list_client_cards,
            commands::clients::client_services,
            commands::clients::set_client_preference,
            commands::clients::refresh_client,
            commands::clients::open_client,
            commands::update_appearance,
            commands::visuals::update_hud_visual_config,
            commands::set_hud_mode,
            commands::set_appearance,
            commands::set_glow_visuals,
            commands::set_living_bots,
            standalone_windows::open_settings_window,
            standalone_windows::open_statistics_window,
            commands::update_hotkeys,
            commands::set_language,
            commands::get_autostart_status,
            commands::set_autostart,
            commands::screens::list_monitors,
            commands::screens::set_monitor_index,
            commands::screens::set_target_screen,
            commands::screens::set_screen_enabled,
            commands::screens::set_hud_on_all_screens,
            commands::screens::set_screen_agent_filter,
            commands::screens::set_screen_dock_side,
            hud_input::hud_report_regions,
            hud_input::drag::hud_drag_start,
            commands::revoke_session_rule,
            commands::add_global_allow_tool,
            commands::remove_global_allow_tool,
            commands::clear_history,
            commands::simulate_usage_record,
            commands::export_ledger_csv,
            commands::clear_ledger,
            commands::ledger::ledger_statistics,
            commands::ledger::ledger_session_usage,
            commands::ledger::ledger_session_detail,
            commands::ledger::ledger_heatmap,
            commands::ledger::ledger_price_list,
            commands::ledger::set_ledger_pricing,
            commands::simulate_approval,
            commands::simulate_session_event,
            commands::get_hook_configs,
            commands::install_hook_config,
            commands::uninstall_hook_config,
            commands::get_health_diagnostics,
            commands::run_e2e_hook_test,
            commands::test_toast_notification,
            commands::screens::reposition_windows,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
