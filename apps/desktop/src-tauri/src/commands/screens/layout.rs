//! Geometry-command helpers: resolving a calling window's screen, computing
//! its work area, and writing global-vs-per-screen layout. Split from
//! `screens.rs` for size.
use crate::hud_screens::{self, screen_for_label};
use crate::AppSharedState;
use hud_core::{DockSide, RailSnapMode, ScreenHudView};
use hud_platform_win::window::{enumerate_monitors, snap_rail_y_ratio, MonitorWorkArea};
use tauri::{AppHandle, State, WebviewWindow};

pub(super) fn screen_of(state: &State<'_, AppSharedState>, window: &WebviewWindow) -> Option<ScreenHudView> {
    screen_for_label(&state.manager, window.label())
}

/// The screen a surface belongs to: the calling rail's screen, else the
/// target screen (drawer commands, legacy callers).
pub(super) fn active_screen(state: &State<'_, AppSharedState>, window: &WebviewWindow) -> Option<ScreenHudView> {
    screen_of(state, window).or_else(|| {
        state
            .manager
            .screens()
            .into_iter()
            .find(|screen| screen.is_target)
    })
}

pub(super) fn work_area_for(screen: &ScreenHudView) -> Option<MonitorWorkArea> {
    let monitors = enumerate_monitors();
    let found = monitors
        .iter()
        .find(|m| m.screen_id == screen.screen_id)
        .or_else(|| monitors.get(screen.index))?;
    Some(MonitorWorkArea {
        left: found.left,
        top: found.top,
        right: found.right,
        bottom: found.bottom,
        dpi_scale: found.dpi_scale,
    })
}

/// Collapse state of one screen: the target keeps the legacy global flag.
pub(super) fn collapse_screen(state: &State<'_, AppSharedState>, screen: &ScreenHudView, collapsed: bool) {
    if screen.is_target {
        let _ = state.manager.set_rail_collapsed(collapsed);
    } else {
        let _ = state.manager.set_screen_collapsed(&screen.screen_id, collapsed);
    }
}

/// Dock-side writes: global for the target screen, per-screen override else.
pub(super) fn write_side(state: &State<'_, AppSharedState>, screen: &ScreenHudView, side: DockSide) {
    if screen.is_target {
        state.manager.update_config(|c| c.dock_side = side);
    } else {
        state
            .manager
            .set_screen_layout(&screen.screen_id, Some(side), None, None);
    }
}

pub(super) fn write_ratio(state: &State<'_, AppSharedState>, screen: &ScreenHudView, ratio: f64, mode: RailSnapMode) {
    let snapped = snap_rail_y_ratio(ratio, mode);
    if screen.is_target {
        state.manager.update_config(|c| c.rail_y_ratio = snapped);
    } else {
        state
            .manager
            .set_screen_layout(&screen.screen_id, None, Some(snapped), None);
    }
}

/// Expanding on a fixed canvas never moves a window; only layout writes do.
pub(super) fn refresh_geometry(app: &AppHandle, state: &State<'_, AppSharedState>) {
    hud_screens::reconcile(app, &state.manager);
    hud_screens::position_all(app);
}
