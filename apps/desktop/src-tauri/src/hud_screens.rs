//! Per-screen HUD surfaces: one rail per enabled display, the single drawer
//! following the target screen. Rails keep a fixed canvas — the window never
//! moves between collapse states, so expanding is a page repaint rather than
//! a window move WebView2 would chase with a stale frame (the right/bottom
//! edge "jump and blink" on high-refresh displays). Screens are addressed by
//! their persistent device-path identity, not the drift-prone GDI name.
use crate::{drawer_focus, recovery::watch_window, AppSharedState};
use hud_core::{DockSide, HudConfig, HudStateManager, ScreenHudView};
use hud_platform_win::window::{
    apply_hud_window_style, compute_dock_positions, enumerate_monitors, MonitorWorkArea,
};
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

pub const RAIL_W: f64 = 56.0;
pub const RAIL_H: f64 = 340.0;
pub const DRAWER_W: f64 = 416.0;
pub const DRAWER_H: f64 = 580.0;
pub const DRAWER_LABEL: &str = "hud-drawer";
pub const TARGET_RAIL_LABEL: &str = "hud-rail";

/// Tauri-safe percent encoding for a screen id in a URL query value.
fn query_screen(screen_id: &str) -> String {
    screen_id
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// The work area of one display from a monitor list, addressed by persistent
/// screen id first and the session-only index second.
pub fn work_area_of(monitors: &[hud_core::MonitorInfoView], screen: &ScreenHudView) -> Option<MonitorWorkArea> {
    monitors
        .iter()
        .find(|m| m.screen_id == screen.screen_id)
        .or_else(|| monitors.get(screen.index))
        .map(|m| MonitorWorkArea {
            left: m.left,
            top: m.top,
            right: m.right,
            bottom: m.bottom,
            dpi_scale: m.dpi_scale,
        })
}

/// Placement helper: the expanded rail frame and the drawer spot beside it.
/// Collapse is a page-rendered peek inside the same frame, never a move.
pub fn dock_frame(work: MonitorWorkArea, side: DockSide, ratio: f64) -> (i32, i32, i32, i32) {
    let pos = compute_dock_positions(work, side, ratio, RAIL_W, RAIL_H, DRAWER_W, DRAWER_H, false);
    (pos.rail_x, pos.rail_y, pos.drawer_x, pos.drawer_y)
}

/// Pushes the live monitor catalog into the manager, creating rail windows
/// for newly enabled screens and closing removed ones. The target screen
/// keeps the plain `hud-rail` label from tauri.conf.json.
pub fn reconcile(app: &AppHandle, manager: &HudStateManager) -> Vec<ScreenHudView> {
    let monitors = enumerate_monitors();
    let screens = manager.sync_screens(monitors);
    for screen in &screens {
        let window = app.get_webview_window(&screen.window_label);
        match (window, screen.enabled) {
            (Some(window), true) => position_rail(&window, screen),
            (Some(window), false) => {
                // A disabled extra rail is closed; the plain hud-rail window
                // is config-owned and only ever hidden.
                if screen.window_label != TARGET_RAIL_LABEL {
                    let _ = window.close();
                }
            }
            (None, true) if screen.window_label != TARGET_RAIL_LABEL => {
                spawn_rail(app, manager, screen);
            }
            (None, true) => tracing::warn!("Target rail window {} missing", TARGET_RAIL_LABEL),
            (None, false) => {}
        }
    }
    screens
}

fn spawn_rail(app: &AppHandle, _manager: &HudStateManager, screen: &ScreenHudView) {
    let url = format!("index.html?view=rail&screen={}", query_screen(&screen.screen_id));
    let build = WebviewWindowBuilder::new(app, &screen.window_label, WebviewUrl::App(url.into()))
        .title("Agent HUD")
        .decorations(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .transparent(true)
        .shadow(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build();
    let window = match build {
        Ok(window) => window,
        Err(error) => {
            tracing::warn!("Could not create rail for {}: {error}", screen.screen_id);
            return;
        }
    };
    if let Ok(hwnd) = window.hwnd() {
        apply_hud_window_style(hwnd.0 as isize);
    }
    let shared = app.state::<AppSharedState>();
    watch_window(
        app,
        &window,
        &screen.window_label,
        shared.manager.clone(),
        shared.recovery_tracker.clone(),
    );
    position_rail(&window, screen);
    let _ = window.show();
}

/// Moves one rail to its fixed expanded frame on its own screen.
fn position_rail(window: &tauri::WebviewWindow, screen: &ScreenHudView) {
    let monitors = enumerate_monitors();
    let Some(work) = work_area_of(&monitors, screen) else {
        return;
    };
    let (rail_x, rail_y, _, _) = dock_frame(work, screen.dock_side, screen.rail_y_ratio);
    let _ = window.set_position(PhysicalPosition::new(rail_x, rail_y));
}

/// Repositions every rail (its fixed expanded frame) and the drawer (beside
/// the target screen's rail). Collapse never moves anything.
pub fn position_all(app: &AppHandle) {
    let Some(shared) = app.try_state::<AppSharedState>() else {
        return;
    };
    let manager = &shared.manager;
    let monitors = enumerate_monitors();
    for screen in manager.screens() {
        if !screen.enabled {
            continue;
        }
        if let Some(window) = app.get_webview_window(&screen.window_label) {
            position_rail(&window, &screen);
        }
        if screen.is_target {
            if let Some(drawer) = app.get_webview_window(DRAWER_LABEL) {
                if let Some(work) = work_area_of(&monitors, &screen) {
                    let (_, _, drawer_x, drawer_y) =
                        dock_frame(work, screen.dock_side, screen.rail_y_ratio);
                    let _ = drawer.set_position(PhysicalPosition::new(drawer_x, drawer_y));
                }
            }
        }
    }
}

/// Places the drawer beside the rail of `screen_id` (a hover on a non-target
/// screen opens the drawer there).
pub fn position_drawer_for_screen(app: &AppHandle, screen_id: &str) {
    let Some(shared) = app.try_state::<AppSharedState>() else {
        return;
    };
    let screens = shared.manager.screens();
    let Some(screen) = screens
        .iter()
        .find(|s| s.screen_id == screen_id && s.enabled)
    else {
        return;
    };
    let monitors = enumerate_monitors();
    let Some(work) = work_area_of(&monitors, screen) else {
        return;
    };
    let (_, _, drawer_x, drawer_y) = dock_frame(work, screen.dock_side, screen.rail_y_ratio);
    if let Some(drawer) = app.get_webview_window(DRAWER_LABEL) {
        let _ = drawer.set_position(PhysicalPosition::new(drawer_x, drawer_y));
    }
}

/// Shows the drawer for a rail's screen: positions it there first, then shows.
pub fn show_drawer(app: &AppHandle, screen_id: &str) {
    position_drawer_for_screen(app, screen_id);
    if let Some(drawer) = app.get_webview_window(DRAWER_LABEL) {
        let _ = drawer.show();
    }
}

pub fn hide_drawer(app: &AppHandle) {
    if let Some(drawer) = app.get_webview_window(DRAWER_LABEL) {
        drawer_focus::hide(&drawer);
    }
}

/// Resolves which screen a rail window belongs to, from its label.
pub fn screen_for_label(manager: &HudStateManager, label: &str) -> Option<ScreenHudView> {
    manager
        .screens()
        .into_iter()
        .find(|screen| screen.window_label == label)
}

/// Legacy adapter kept for recovery/snapshot-stream call sites: the collapse
/// flag no longer moves windows, so every call simply repositions all
/// surfaces at their fixed frames.
pub fn position_windows_legacy(app: &AppHandle, _config: &HudConfig, _rail_collapsed: bool) {
    position_all(app);
}
