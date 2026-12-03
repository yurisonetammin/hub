//! Per-screen HUD canvases: one transparent window per enabled display, big
//! enough for rail + drawer extents. The rail hugs the screen edge and the
//! drawer grows inward from it in-page, so expanding is a page repaint rather
//! than a window move WebView2 would chase with a stale frame (the right/
//! bottom edge "jump and blink" on high-refresh displays). Screens are
//! addressed by their persistent device-path identity, not the GDI name.
use crate::{recovery::watch_window, AppSharedState};
use hud_core::{HudConfig, HudMode, HudStateManager, MonitorInfoView, ScreenHudView};
use hud_platform_win::window::{
    apply_hud_window_style, compute_canvas, compute_notch_canvas, enumerate_monitors, HudCanvas,
    MonitorWorkArea,
};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

static RAIL_SPAWN_LOCK: Mutex<()> = Mutex::new(());

/// Logical sizes: the vertical rail column and the drawer panel it grows.
/// Top/bottom edges render the rail as a horizontal row of the swapped size.
pub const RAIL_W: f64 = 46.0;
pub const RAIL_H: f64 = 440.0;
pub const RAIL_HORIZONTAL_W: f64 = 900.0;
pub const DRAWER_W: f64 = 480.0;
pub const DRAWER_H: f64 = 740.0;

/// Logical sizes for the top-center Notch ("Dynamic Island") form factor.
/// Must mirror `NOTCH_*` constants in `apps/desktop/src/screenLayout.ts`.
pub const NOTCH_CANVAS_W: f64 = 920.0;
pub const NOTCH_BAR_W: f64 = 860.0;
pub const NOTCH_BAR_H: f64 = 38.0;
pub const NOTCH_PANEL_W: f64 = 480.0;
pub const NOTCH_PANEL_H: f64 = 740.0;
pub const NOTCH_PAD: f64 = 10.0;
pub const NOTCH_CANVAS_H: f64 = NOTCH_BAR_H + NOTCH_PANEL_H + NOTCH_PAD;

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

/// The fixed canvas for one screen: in `Simple` mode, rail dims follow the
/// rail's edge orientation; in `Notch` mode, the canvas anchors top-center.
pub fn canvas_for(work: MonitorWorkArea, screen: &ScreenHudView, mode: HudMode) -> HudCanvas {
    if mode == HudMode::Notch {
        return compute_notch_canvas(
            work,
            NOTCH_BAR_W,
            NOTCH_BAR_H,
            NOTCH_PANEL_W,
            NOTCH_PANEL_H,
            NOTCH_CANVAS_W,
            NOTCH_CANVAS_H,
        );
    }
    let side = screen.dock_side;
    let (rail_w, rail_h) = match side.vertical_rail() {
        true => (RAIL_W, RAIL_H),
        false => (RAIL_HORIZONTAL_W, RAIL_W),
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
    let mode = manager.config().hud_mode;
    for screen in &screens {
        let window = app.get_webview_window(&screen.window_label);
        match (window, screen.enabled) {
            (Some(window), true) => position_window(&window, screen, mode),
            (Some(window), false) => {
                // A disabled extra canvas is closed; the plain hud-rail window
                // is config-owned and only ever hidden.
                if screen.window_label != TARGET_LABEL {
                    let _ = window.close();
                }
            }
            (None, true) if screen.window_label != TARGET_LABEL => {
                spawn_rail(app, screen, mode);
            }
            (None, true) => tracing::warn!("Target canvas window {} missing", TARGET_LABEL),
            (None, false) => {}
        }
    }
    screens
}

fn spawn_rail(app: &AppHandle, screen: &ScreenHudView, mode: HudMode) {
    let app = app.clone();
    let screen = screen.clone();
    tauri::async_runtime::spawn(async move {
        let _guard = RAIL_SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if app.get_webview_window(&screen.window_label).is_some() {
            return;
        }
        let url = format!("index.html?view=rail&screen={}", query_screen(&screen.screen_id));
        let (init_w, init_h) = match mode {
            HudMode::Notch => (NOTCH_CANVAS_W, NOTCH_CANVAS_H),
            HudMode::Simple => match screen.dock_side.vertical_rail() {
                true => (RAIL_W + DRAWER_W, DRAWER_H),
                false => (RAIL_HORIZONTAL_W.max(DRAWER_W), RAIL_W + DRAWER_H),
            },
        };
        let build = WebviewWindowBuilder::new(&app, &screen.window_label, WebviewUrl::App(url.into()))
            .title("Agent HUD")
            .inner_size(init_w, init_h)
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
            &app,
            &window,
            &screen.window_label,
            shared.manager.clone(),
            shared.recovery_tracker.clone(),
        );
        position_window(&window, &screen, mode);
        let _ = window.show();
    });
}

/// Places one canvas window at its screen's fixed frame. Sizing happens only
/// when the outer size actually differs, so a same-size configure causes no
/// WebView2 resize churn.
fn position_window(window: &tauri::WebviewWindow, screen: &ScreenHudView, mode: HudMode) {
    let monitors = enumerate_monitors();
    let Some(work) = work_area_of(&monitors, screen) else {
        return;
    };
    let canvas = canvas_for(work, screen, mode);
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
    let mode = shared.manager.config().hud_mode;
    for screen in shared.manager.screens() {
        if !screen.enabled {
            continue;
        }
        if let Some(window) = app.get_webview_window(&screen.window_label) {
            position_window(&window, &screen, mode);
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
