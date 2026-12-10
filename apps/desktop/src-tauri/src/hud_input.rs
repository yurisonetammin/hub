//! Native HUD input ownership: each page reports the rectangles a click may
//! land in, and one poller hit-tests the live pointer against them. Outside
//! them the transparent window passes the cursor through, so a fixed canvas
//! never blocks the user's apps; inside them the DOM receives events again
//! and pointer state (buttons follow the user's swapped primary button) is
//! published for hover logic that must not depend on DOM enter/leave.
use hud_platform_win::pointer::{pointer_state, PointerState};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

/// A rectangle the page accepts clicks in, in CSS pixels relative to the
/// window viewport (as getBoundingClientRect reports them).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InteractiveRegion {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudPointer {
    pub label: String,
    pub screen_id: Option<String>,
    pub inside: bool,
    /// Pointer position in the window viewport, CSS pixels, when inside.
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub buttons: Option<u32>,
    pub alt_key: Option<bool>,
    pub ctrl_key: Option<bool>,
    pub meta_key: Option<bool>,
    pub shift_key: Option<bool>,
}

#[derive(Default)]
struct Surface {
    regions: Vec<InteractiveRegion>,
    screen_id: Option<String>,
    ignoring: bool,
    inside: bool,
    last_inside_emit: Option<Instant>,
}

#[derive(Default)]
pub struct HudInput {
    surfaces: Arc<Mutex<HashMap<String, Surface>>>,
    drag: Mutex<Option<DragState>>,
    poller_started: AtomicBool,
}

pub mod drag;
use drag::{ensure_poller, step_drag, DragState};

pub(super) fn lock<T>(guard: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    guard.lock().unwrap_or_else(PoisonError::into_inner)
}

#[tauri::command]
pub fn hud_report_regions(
    app: AppHandle,
    window: WebviewWindow,
    regions: Vec<InteractiveRegion>,
    screen_id: Option<String>,
) -> Result<(), String> {
    if regions.iter().any(|region| {
        !region.x.is_finite()
            || !region.y.is_finite()
            || !region.width.is_finite()
            || !region.height.is_finite()
            || region.width < 0.0
            || region.height < 0.0
    }) {
        return Err("HUD regions must contain finite coordinates and non-negative sizes".into());
    }
    let label = window.label().to_string();
    let app = app.clone();
    {
        let state = app.state::<HudInput>();
        let mut surfaces = lock(&state.surfaces);
        let entry = surfaces.entry(label).or_default();
        if entry.regions != regions {
            entry.regions = regions;
            entry.last_inside_emit = None;
        }
        if screen_id.is_some() {
            entry.screen_id = screen_id;
        }
    }
    ensure_poller(&app);
    Ok(())
}

/// Samples every reported surface at 32 ms: accepts input only inside the
/// regions, and emits hud://pointer on transitions (throttled while merely
/// hovering). A failed pointer read never leaves a canvas blocking the user.
pub(super) fn poll_pointer(app: AppHandle) {
    loop {
        let Some(pointer) = pointer_state() else {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        let state = app.state::<HudInput>();
        if let Some(mut drag) = lock(&state.drag).take() {
            step_drag(&app, &state, &mut drag, &pointer);
            // Dragging re-checks at 16 ms for smooth native feedback.
            std::thread::sleep(Duration::from_millis(16));
            continue;
        }
        let labels: Vec<String> = lock(&state.surfaces).keys().cloned().collect();
        for label in labels {
            let (regions, was_inside) = {
                let mut surfaces = lock(&state.surfaces);
                let surface = surfaces.entry(label.clone()).or_default();
                (surface.regions.clone(), surface.inside)
            };
            let Some(window) = app.get_webview_window(&label) else {
                lock(&state.surfaces).remove(&label);
                continue;
            };
            if !window.is_visible().unwrap_or(false) {
                apply_ignore(&window, &state, &label, true);
                continue;
            }
            let local = point_in_window(&window, &regions, &pointer);
            let inside = local.is_some();
            apply_ignore(&window, &state, &label, !inside);
            let transition = inside != was_inside;
            let throttle_expired = {
                let mut surfaces = lock(&state.surfaces);
                let surface = surfaces.entry(label.clone()).or_default();
                let expired = surface
                    .last_inside_emit
                    .is_none_or(|last| last.elapsed() >= Duration::from_millis(83));
                if inside && (transition || expired) {
                    surface.last_inside_emit = Some(Instant::now());
                } else if !inside {
                    surface.last_inside_emit = None;
                }
                // Write the sampled state back, or the next tick would compare
                // against a stale `inside`: leave transitions would never fire
                // and hover emits would bypass the throttle entirely.
                surface.inside = inside;
                expired
            };
            if transition || (inside && throttle_expired) {
                emit_pointer(&app, &label, &state, &pointer, local, inside);
            }
        }
        std::thread::sleep(Duration::from_millis(32));
    }
}

/// The pointer in the window's viewport, if it is inside any region.
fn point_in_window(
    window: &WebviewWindow,
    regions: &[InteractiveRegion],
    pointer: &PointerState,
) -> Option<(f64, f64)> {
    if regions.is_empty() {
        return None;
    }
    let position = window.inner_position().ok()?;
    let scale = window.scale_factor().ok()?;
    point_in_regions(regions, (pointer.x, pointer.y), (position.x, position.y), scale)
}

fn point_in_regions(regions: &[InteractiveRegion], pointer: (i32, i32), origin: (i32, i32), scale: f64) -> Option<(f64, f64)> {
    if !scale.is_finite() || scale <= 0.0 { return None; }
    let x = (f64::from(pointer.0) - f64::from(origin.0)) / scale;
    let y = (f64::from(pointer.1) - f64::from(origin.1)) / scale;
    regions.iter().find(|region| {
        x >= region.x && y >= region.y && x < region.x + region.width && y < region.y + region.height
    }).map(|_| (x, y))
}

pub(super) fn apply_ignore(window: &WebviewWindow, state: &tauri::State<HudInput>, label: &str, ignore: bool) {
    {
        let mut surfaces = lock(&state.surfaces);
        let surface = surfaces.entry(label.to_string()).or_default();
        if surface.ignoring == ignore {
            return;
        }
        surface.ignoring = ignore;
    }
    if window.set_ignore_cursor_events(ignore).is_err() {
        let mut surfaces = lock(&state.surfaces);
        if let Some(surface) = surfaces.get_mut(label) {
            surface.ignoring = !ignore;
        }
    }
}

fn emit_pointer(
    app: &AppHandle,
    label: &str,
    state: &tauri::State<HudInput>,
    pointer: &PointerState,
    local: Option<(f64, f64)>,
    inside: bool,
) {
    let screen_id = lock(&state.surfaces).get(label).and_then(|s| s.screen_id.clone());
    let (x, y) = match local {
        Some((x, y)) => (Some(x), Some(y)),
        None => (None, None),
    };
    let event = HudPointer {
        label: label.to_string(),
        screen_id,
        inside,
        x,
        y,
        buttons: Some(pointer.buttons),
        alt_key: Some(pointer.alt),
        ctrl_key: Some(pointer.ctrl),
        meta_key: Some(pointer.meta),
        shift_key: Some(pointer.shift),
    };
    let _ = app.emit_to(label, "hud://pointer", &event);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_css_regions_at_scaled_secondary_screen_coordinates() {
        let region = [InteractiveRegion { x: 8.0, y: 8.0, width: 32.0, height: 32.0 }];
        let origin = (-640, 120);
        assert_eq!(point_in_regions(&region, (-620, 140), origin, 1.25), Some((16.0, 16.0)));
        assert_eq!(point_in_regions(&region, (-616, 144), origin, 1.5), Some((16.0, 16.0)));
        assert_eq!(point_in_regions(&region, (-580, 150), origin, 1.5), None);
    }
}
