//! Screen-aware HUD geometry: rails are per-display surfaces addressed by
//! persistent screen ids, and the single drawer follows the screen it was
//! opened from. Layout writes go to the global config for the target screen
//! (its legacy keys) and to per-screen overrides for every other display, so
//! independent screens stay independently docked across replug and reorder.
use crate::hud_screens;
use crate::{position_windows, AppSharedState};
use hud_core::{AgentKind, DockSide, HudSnapshot, MonitorInfoView, ScreenHudView};
use hud_platform_win::window::enumerate_monitors;
use tauri::{AppHandle, State, WebviewWindow};

mod layout;
use layout::{active_screen, collapse_screen, refresh_geometry, work_area_for, write_ratio, write_side};

#[tauri::command]
pub fn set_dock_side(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    window: WebviewWindow,
    side: DockSide,
) -> HudSnapshot {
    if let Some(screen) = active_screen(&state, &window) {
        collapse_screen(&state, &screen, false);
        write_side(&state, &screen, side);
    }
    refresh_geometry(&app, &state);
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
    let monitors = enumerate_monitors();
    let count = monitors.len().max(1);
    let safe_idx = index % count;
    let screen_id = monitors.get(safe_idx).map(|m| m.screen_id.clone());
    state
        .manager
        .update_config(|c| {
            c.monitor_index = safe_idx;
            c.screen_id = screen_id;
        });
    refresh_geometry(&app, &state);
    state.manager.snapshot()
}

/// Pins the HUD (and drawer) to a display by its persistent screen id.
#[tauri::command]
pub fn set_target_screen(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    screen_id: String,
) -> HudSnapshot {
    state
        .manager
        .update_config(|c| c.screen_id = Some(screen_id));
    refresh_geometry(&app, &state);
    state.manager.snapshot()
}

#[tauri::command]
pub fn set_screen_enabled(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    screen_id: String,
    enabled: bool,
) -> HudSnapshot {
    state.manager.set_screen_enabled(&screen_id, enabled);
    refresh_geometry(&app, &state);
    state.manager.snapshot()
}

/// Flips one display's dock side; the target screen writes the global key.
#[tauri::command]
pub fn set_screen_dock_side(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    screen_id: String,
    side: DockSide,
) -> HudSnapshot {
    let screens = state.manager.screens();
    if let Some(screen) = screens.iter().find(|s| s.screen_id == screen_id) {
        write_side(&state, screen, side);
        refresh_geometry(&app, &state);
    }
    state.manager.snapshot()
}

/// Narrows one screen's rail capsules to these agents; empty shows all.
#[tauri::command]
pub fn set_screen_agent_filter(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    screen_id: String,
    agents: Vec<AgentKind>,
) -> HudSnapshot {
    state.manager.set_screen_agent_filter(&screen_id, agents);
    refresh_geometry(&app, &state);
    state.manager.snapshot()
}

/// Shows the rail on every connected display (per-screen overrides still win).
#[tauri::command]
pub fn set_hud_on_all_screens(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    enabled: bool,
) -> HudSnapshot {
    state
        .manager
        .update_config(|c| c.hud_on_all_screens = enabled);
    refresh_geometry(&app, &state);
    state.manager.snapshot()
}

#[tauri::command]
pub fn nudge_rail_y(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    window: WebviewWindow,
    delta_y_px: i32,
) -> HudSnapshot {
    if let Some(screen) = active_screen(&state, &window) {
        if let Some(work) = work_area_for(&screen) {
            let usable_h = ((work.bottom - work.top) as f64 - 360.0 * work.dpi_scale).max(100.0);
            let delta_ratio = (delta_y_px as f64) / usable_h;
            let snap_mode = state.manager.config().rail_snap_mode;
            write_ratio(&state, &screen, screen.rail_y_ratio + delta_ratio, snap_mode);
        }
    }
    refresh_geometry(&app, &state);
    state.manager.snapshot()
}

#[tauri::command]
pub fn set_rail_y_ratio(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    window: WebviewWindow,
    ratio: f64,
) -> HudSnapshot {
    if let Some(screen) = active_screen(&state, &window) {
        let snap_mode = state.manager.config().rail_snap_mode;
        write_ratio(&state, &screen, ratio, snap_mode);
    }
    refresh_geometry(&app, &state);
    state.manager.snapshot()
}

#[tauri::command]
pub fn snap_rail_anchor(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    window: WebviewWindow,
    anchor: String,
) -> HudSnapshot {
    let ratio = match anchor.as_str() {
        "top" => 0.14,
        "bottom" => 0.78,
        _ => 0.44,
    };
    if let Some(screen) = active_screen(&state, &window) {
        collapse_screen(&state, &screen, false);
        let snap_mode = state.manager.config().rail_snap_mode;
        write_ratio(&state, &screen, ratio, snap_mode);
    }
    refresh_geometry(&app, &state);
    state.manager.snapshot()
}

/// Expands or collapses the calling canvas's in-page drawer.
#[tauri::command]
pub fn set_drawer_visible(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    window: WebviewWindow,
    visible: bool,
) {
    let Some(screen) = active_screen(&state, &window) else {
        return;
    };
    if visible {
        collapse_screen(&state, &screen, false);
        let _ = window.show();
        open_drawer(&app, &state, &screen);
    } else {
        close_drawer(&app, &state, &screen);
    }
}

/// Expands one screen's in-canvas drawer; while nothing is pinned, drawers on
/// other screens close so only one panel is out at a time.
fn open_drawer(
    app: &AppHandle,
    state: &State<'_, AppSharedState>,
    screen: &ScreenHudView,
) {
    let pinned = state.manager.config().drawer_pinned;
    if !pinned {
        for other in state.manager.screens() {
            if other.screen_id != screen.screen_id && other.drawer_open {
                let _ = state.manager.set_screen_drawer_open(&other.screen_id, false);
                crate::drawer_focus::release_screen(app, &other.window_label);
            }
        }
    }
    let _ = state.manager.set_screen_drawer_open(&screen.screen_id, true);
}

fn close_drawer(app: &AppHandle, state: &State<'_, AppSharedState>, screen: &ScreenHudView) {
    let _ = state.manager.set_screen_drawer_open(&screen.screen_id, false);
    crate::drawer_focus::release_screen(app, &screen.window_label);
}

#[tauri::command]
pub fn set_drawer_pinned(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    window: WebviewWindow,
    pinned: bool,
) -> HudSnapshot {
    if pinned {
        if let Some(screen) = active_screen(&state, &window) {
            collapse_screen(&state, &screen, false);
            let _ = state.manager.set_screen_drawer_open(&screen.screen_id, true);
        }
    }
    state.manager.update_config(|c| c.drawer_pinned = pinned);
    refresh_geometry(&app, &state);
    state.manager.snapshot()
}

/// Hover events carry the calling window: its screen collapses/expands on a
/// fixed canvas (no window moves), and the drawer opens on that screen.
#[tauri::command]
pub fn set_hover_state(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    window: WebviewWindow,
    target: String,
    hovered: bool,
) {
    let screen = active_screen(&state, &window);
    match target.as_str() {
        "rail" => state.rail_hovered.store(hovered, std::sync::atomic::Ordering::Relaxed),
        "drawer" => state.drawer_hovered.store(hovered, std::sync::atomic::Ordering::Relaxed),
        _ => return,
    }
    let gen = state.hover_gen.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;

    if target == "rail" && hovered {
        if let Some(screen) = &screen {
            collapse_screen(&state, screen, false);
            let rail_hovered = state.rail_hovered.clone();
            let mgr = state.manager.clone();
            let screen_id = screen.screen_id.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(160)).await;
                if rail_hovered.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = mgr.set_screen_drawer_open(&screen_id, true);
                }
            });
        }
    } else if !hovered {
        let rail_hovered = state.rail_hovered.clone();
        let drawer_hovered = state.drawer_hovered.clone();
        let hover_gen = state.hover_gen.clone();
        let mgr = state.manager.clone();
        let app_handle = app.clone();
        let screen = screen.map(|s| (s.screen_id.clone(), s.window_label.clone(), s.is_target));
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(480)).await;
            while hover_gen.load(std::sync::atomic::Ordering::Relaxed) == gen
                && crate::drawer_focus::is_active(&app_handle)
            {
                tokio::time::sleep(std::time::Duration::from_millis(480)).await;
            }
            if hover_gen.load(std::sync::atomic::Ordering::Relaxed) == gen
                && !rail_hovered.load(std::sync::atomic::Ordering::Relaxed)
                && !drawer_hovered.load(std::sync::atomic::Ordering::Relaxed)
            {
                let snap = mgr.snapshot();
                if !snap.config.drawer_pinned && snap.approvals.is_empty() {
                    if let Some((screen_id, window_label, _)) = &screen {
                        let _ = mgr.set_screen_drawer_open(screen_id, false);
                        crate::drawer_focus::release_screen(&app_handle, window_label);
                    }
                    if snap.config.rail_auto_hide {
                        tokio::time::sleep(std::time::Duration::from_millis(180)).await;
                        if hover_gen.load(std::sync::atomic::Ordering::Relaxed) == gen
                            && !rail_hovered.load(std::sync::atomic::Ordering::Relaxed)
                            && !drawer_hovered.load(std::sync::atomic::Ordering::Relaxed)
                        {
                            let latest = mgr.snapshot();
                            if latest.config.rail_auto_hide
                                && !latest.config.drawer_pinned
                                && latest.approvals.is_empty()
                            {
                                if let Some((screen_id, _, is_target)) = &screen {
                                    if *is_target {
                                        let _ = mgr.set_rail_collapsed(true);
                                    } else {
                                        let _ = mgr.set_screen_collapsed(screen_id, true);
                                    }
                                }
                            }
                        }
                    }
                    // A pinned drawer stays out; the fixed canvas needs no
                    // window operation to keep it there.
                    let _ = snap.config.drawer_pinned;
                }
            }
        });
    }
}

#[tauri::command]
pub fn reposition_windows(app: AppHandle, state: State<'_, AppSharedState>) {
    let cfg = state.manager.config();
    position_windows(&app, &cfg, state.manager.is_rail_collapsed());
    hud_screens::reconcile(&app, &state.manager);
}
