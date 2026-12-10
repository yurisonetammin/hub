//! The system tray: menu items, tooltip, menu events and the icon's clicks.
//! Moved out of `lib.rs` for the file-size limit; the tray is self-contained
//! apart from `toggle_drawer` and `position_windows`.
use crate::{position_windows, standalone_windows, toggle_drawer};
use hud_core::{AgentKind, DockSide, HudStateManager, SessionSource};
use hud_l10n::tr;
use hud_platform_win::window::enumerate_monitors;
use serde_json::json;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle,
};

pub(crate) fn install(app: &AppHandle, manager: &HudStateManager) -> tauri::Result<()> {
    let toggle_item = MenuItem::with_id(app, "toggle", tr!("tray.toggle_drawer"), true, None::<&str>)?;
    let workspace_item = MenuItem::with_id(app, "open_workspace", tr!("workspace.title"), true, None::<&str>)?;
    let settings_item = MenuItem::with_id(app, "open_settings", standalone_windows::tr_or("tray.open_settings", "drawer.tab_rules"), true, None::<&str>)?;
    let stats_item = MenuItem::with_id(app, "open_statistics", standalone_windows::tr_or("tray.open_statistics", "ledger.analytics"), true, None::<&str>)?;
    let dock_left = MenuItem::with_id(app, "dock_left", tr!("tray.dock_left"), true, None::<&str>)?;
    let dock_right = MenuItem::with_id(app, "dock_right", tr!("tray.dock_right"), true, None::<&str>)?;
    let next_mon = MenuItem::with_id(app, "next_monitor", tr!("tray.next_monitor"), true, None::<&str>)?;
    let sim_item = MenuItem::with_id(app, "sim_agy", tr!("tray.sim_agy"), true, None::<&str>)?;
    let repo_item = MenuItem::with_id(app, "reposition", tr!("tray.reposition"), true, None::<&str>)?;
    let dnd_item = MenuItem::with_id(app, "dnd", tr!("tray.dnd"), true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", tr!("tray.quit"), true, None::<&str>)?;
    let tray_menu = Menu::with_items(app, &[&workspace_item, &toggle_item, &settings_item, &stats_item, &dock_left, &dock_right, &next_mon, &sim_item, &repo_item, &dnd_item, &quit_item])?;

    let mgr_tray_menu = manager.clone();
    let mgr_tray_click = manager.clone();
    TrayIconBuilder::with_id("main-tray")
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("Agent HUD · 48 Agents & 30d Ledger")
        .menu(&tray_menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "toggle" => toggle_drawer(app, &mgr_tray_menu),
            "open_workspace" => standalone_windows::spawn_open_workspace(app.clone()),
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
    Ok(())
}
