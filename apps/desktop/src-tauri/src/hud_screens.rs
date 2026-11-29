//! Per-screen HUD canvases: one transparent window per enabled display, big
//! enough for rail + drawer extents. The rail hugs the screen edge and the
//! drawer grows inward from it in-page, so expanding is a page repaint rather
//! than a window move WebView2 would chase with a stale frame (the right/
//! bottom edge "jump and blink" on high-refresh displays). Screens are
//! addressed by their persistent device-path identity, not the GDI name.
use crate::{recovery::watch_window, AppSharedState};
use hud_core::{HudConfig, HudStateManager, MonitorInfoView, ScreenHudView};
use hud_platform_win::window::{
    apply_hud_window_style, compute_canvas, enumerate_monitors, HudCanvas, MonitorWorkArea,
};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

/// Logical sizes: the vertical rail column and the drawer panel it grows.
/// Top/bottom edges render the rail as a horizontal row of the swapped size.
pub const RAIL_W: f64 = 56.0;
pub const RAIL_H: f64 = 340.0;
pub const DRAWER_W: f64 = 416.0;
pub const DRAWER_H: f64 = 580.0;
pub const TARGET_LABEL: &str = "hud-rail";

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
pub fn work_area_of(
    monitors: &[MonitorInfoView],
    screen: &ScreenHudView,
) -> Option<MonitorWorkArea> {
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

/// The fixed canvas for one screen: rail dims follow the rail's orientation
/// (a column on vertical edges, a row on horizontal edges).
pub fn canvas_for(work: MonitorWorkArea, screen: &ScreenHudView) -> HudCanvas {
    let side = screen.dock_side;
    let (rail_w, rail_h) = match side.vertical_rail() {
        true => (RAIL_W, RAIL_H),
        false => (RAIL_H, RAIL_W),
    };
    compute_canvas(
        work, side, screen.rail_y_ratio, rail_w, rail_h, DRAWER_W, DRAWER_H,
    )
}

/// Pushes the live monitor catalog into the manager, creating canvas windows
/// for newly enabled screens and closing removed ones. The target screen
/// keeps the plain `hud-rail` label from tauri.conf.json.
pub fn reconcile(app: &AppHandle, manager: &HudStateManager) -> Vec<ScreenHudView> {
    let monitors = enumerate_monitors();
    let screens = manager.sync_screens(monitors);
    for screen in &screens {
        let window = app.get_webview_window(&screen.window_label);
        match (window, screen.enabled) {
            (Some(window), true) => position_window(&window, screen),
            (Some(window), false) => {
                // A disabled extra canvas is closed; the plain hud-rail window
                // is config-owned and only ever hidden.
                if screen.window_label != TARGET_LABEL {
                    let _ = window.close();
                }
            }
            (None, true) if screen.window_label != TARGET_LABEL => {
                spawn_rail(app, screen);
            }
            (None, true) => tracing::warn!("Target canvas window {} missing", TARGET_LABEL),
            (None, false) => {}
        }
    }
    screens
}

fn spawn_rail(app: &AppHandle, screen: &ScreenHudView) {
    let url = format!("index.html?view=rail&screen={}", query_screen(&screen.screen_id));
    let build = WebviewWindowBuilder::new(app, &screen.window_label, WebviewUrl::App(url.into()))
        .title("Agent HUD")
        .inner_size(RAIL_W + DRAWER_W, DRAWER_H)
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
    crate::drawer_focus::install(&window);
    let shared = app.state::<AppSharedState>();
    watch_window(
        app,
        &window,
        &screen.window_label,
        shared.manager.clone(),
        shared.recovery_tracker.clone(),
    );
    position_window(&window, screen);
    let _ = window.show();
}

/// Places one canvas window at its screen's fixed frame. Sizing happens only
/// when the outer size actually differs, so a same-size configure causes no
/// WebView2 resize churn.
fn position_window(window: &tauri::WebviewWindow, screen: &ScreenHudView) {
    let monitors = enumerate_monitors();
    let Some(work) = work_area_of(&monitors, screen) else {
        return;
    };
    let canvas = canvas_for(work, screen);
    if let Ok(size) = window.outer_size() {
        if size.width != canvas.width as u32 || size.height != canvas.height as u32 {
            let _ = window.set_size(PhysicalSize::new(canvas.width, canvas.height));
        }
    }
    let _ = window.set_position(PhysicalPosition::new(canvas.x, canvas.y));
}

/// Repositions every screen's canvas at its fixed frame. Collapse and drawer
/// expansion never move anything — both are page states.
pub fn position_all(app: &AppHandle) {
    let Some(shared) = app.try_state::<AppSharedState>() else {
        return;
    };
    for screen in shared.manager.screens() {
        if !screen.enabled {
            continue;
        }
        if let Some(window) = app.get_webview_window(&screen.window_label) {
            position_window(&window, &screen);
        }
    }
}

/// Whether a screen id is the configured target screen.
pub fn screen_is_target(manager: &HudStateManager, screen_id: &str) -> bool {
    manager
        .screens()
        .into_iter()
        .find(|s| s.screen_id == screen_id)
        .is_some_and(|s| s.is_target)
}

/// Resolves which screen a canvas window belongs to, from its label.
pub fn screen_for_label(manager: &HudStateManager, label: &str) -> Option<ScreenHudView> {
    manager
        .screens()
        .into_iter()
        .find(|screen| screen.window_label == label)
}

/// Legacy adapter kept for recovery/snapshot-stream call sites: the collapse
/// flag no longer moves windows, so every call simply repositions all
/// canvases at their fixed frames.
pub fn position_windows_legacy(app: &AppHandle, _config: &HudConfig, _rail_collapsed: bool) {
    position_all(app);
}
