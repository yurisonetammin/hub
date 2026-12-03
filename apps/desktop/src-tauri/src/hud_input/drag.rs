//! The native rail drag: the poller follows the held primary button at
//! 16 ms, moving the fixed canvas along its edge, and the placement commits
//! when the button is released — drag feedback like a real window grab,
//! not a jump after the DOM's pointerup.
use super::{apply_ignore, lock, poll_pointer, HudInput};
use crate::AppSharedState;
use hud_platform_win::pointer::{pointer_state, PointerState};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, WebviewWindow};

/// A rail drag the poller carries: the window follows the held button at
/// 16 ms and the placement commits when the button is released — native
/// drag feedback, not a jump after the DOM's pointerup.
pub(super) struct DragState {
    pub label: String,
    pub screen_id: String,
    pub start_ratio: f64,
    pub current_ratio: f64,
    pub start_pointer: (i32, i32),
    /// Travel span the ratio maps onto, physical pixels.
    pub span: f64,
    pub vertical: bool,
}

/// Begins a native rail drag for the calling window's screen. The poller
/// follows the held primary button (16 ms), moving the fixed canvas along
/// its edge; releasing the button commits the placement.
#[tauri::command]
pub fn hud_drag_start(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    let shared = app
        .try_state::<AppSharedState>()
        .ok_or("HUD state unavailable")?;
    if shared.manager.config().hud_mode == hud_core::HudMode::Notch {
        return Ok(());
    }
    let screen = crate::hud_screens::screen_for_label(&shared.manager, window.label())
        .ok_or("This HUD surface is not attached to a connected screen")?;
    let monitors = hud_platform_win::window::enumerate_monitors();
    let work = crate::hud_screens::work_area_of(&monitors, &screen)
        .ok_or("The HUD screen is no longer connected")?;
    let Some(pointer) = pointer_state() else {
        return Err("The pointer state is unavailable".into());
    };
    let scale = work.dpi_scale.max(1.0);
    let margin = (10.0 * scale).round() as f64;
    let vertical = screen.dock_side.vertical_rail();
    let span = if vertical {
        (f64::from(work.bottom - work.top) - crate::hud_screens::RAIL_H * scale - margin * 2.0)
            .max(100.0)
    } else {
        (f64::from(work.right - work.left) - crate::hud_screens::RAIL_HORIZONTAL_W * scale - margin * 2.0)
            .max(100.0)
    };
    let state = app.state::<HudInput>();
    *lock(&state.drag) = Some(DragState {
        label: window.label().to_string(),
        screen_id: screen.screen_id.clone(),
        start_ratio: screen.rail_y_ratio,
        current_ratio: screen.rail_y_ratio,
        start_pointer: (pointer.x, pointer.y),
        span,
        vertical,
    });
    // The held HUD owns the cursor even outside its reported regions.
    apply_ignore(&window, &state, window.label(), false);
    Ok(())
}

/// One 16 ms drag tick: follow the button, or commit the placement on
/// release. A lost window or config write cancels the drag.
pub(super) fn step_drag(app: &AppHandle, state: &tauri::State<HudInput>, drag: &mut DragState, pointer: &PointerState) {
    let released = pointer.buttons & 1 == 0;
    let delta = if drag.vertical {
        f64::from(pointer.y - drag.start_pointer.1)
    } else {
        f64::from(pointer.x - drag.start_pointer.0)
    };
    drag.current_ratio = (drag.start_ratio + delta / drag.span).clamp(0.05, 0.92);
    let Some(shared) = app.try_state::<AppSharedState>() else {
        *lock(&state.drag) = None;
        return;
    };
    let window = match app.get_webview_window(&drag.label) {
        Some(window) => window,
        None => {
            *lock(&state.drag) = None;
            return;
        }
    };
    if released {
        let mode = shared.manager.config().rail_snap_mode;
        let ratio = hud_platform_win::window::snap_rail_y_ratio(drag.current_ratio, mode);
        if crate::hud_screens::screen_is_target(&shared.manager, &drag.screen_id) {
            shared.manager.update_config(|c| c.rail_y_ratio = ratio);
        } else {
            shared
                .manager
                .set_screen_layout(&drag.screen_id, None, Some(ratio), None);
        }
        *lock(&state.drag) = None;
        crate::hud_screens::reconcile(app, &shared.manager);
        crate::hud_screens::position_all(app);
        return;
    }
    // Follow live: rebuild the canvas at the dragged ratio and move it.
    let mode = shared.manager.config().hud_mode;
    if mode == hud_core::HudMode::Notch {
        *lock(&state.drag) = None;
        crate::hud_screens::position_all(app);
        return;
    }
    let screens = shared.manager.screens();
    let Some(mut screen) = screens
        .iter()
        .find(|s| s.screen_id == drag.screen_id)
        .cloned()
    else {
        *lock(&state.drag) = None;
        return;
    };
    screen.rail_y_ratio = drag.current_ratio;
    let monitors = hud_platform_win::window::enumerate_monitors();
    if let Some(work) = crate::hud_screens::work_area_of(&monitors, &screen) {
        let canvas = crate::hud_screens::canvas_for(work, &screen, mode);
        let _ = window.set_position(tauri::PhysicalPosition::new(canvas.x, canvas.y));
    }
}

pub(super) fn ensure_poller(app: &AppHandle) {
    let state = app.state::<HudInput>();
    if state.poller_started.swap(true, Ordering::AcqRel) {
        return;
    }
    let poller_app = app.clone();
    let started = std::thread::Builder::new()
        .name("agent-hud-input".into())
        .spawn(move || poll_pointer(poller_app));
    if let Err(error) = started {
        tracing::warn!("Could not start the HUD pointer watcher: {error}");
        state.poller_started.store(false, Ordering::Release);
    }
}

