use hud_platform_win::window::{
    begin_text_focus, end_text_focus, foreground_window, set_hud_passive, TextFocusOrigin,
};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use tauri::{AppHandle, Manager, WebviewWindow, WindowEvent};
use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC;

/// Every per-screen canvas window (`hud-rail`, `hud-rail-<hex>`) can host a
/// text field in its in-canvas drawer; keyboard leases are tracked per label.
const LABEL_PREFIX: &str = "hud-rail";

fn lock<T>(guard: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    guard.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct DrawerFocus(Mutex<HashMap<String, Lease>>);

struct Lease {
    /// The window that held the keyboard before the HUD borrowed it.
    origin: Option<TextFocusOrigin>,
}

pub fn is_active(app: &AppHandle) -> bool {
    app.try_state::<DrawerFocus>()
        .is_some_and(|state| !lock(&state.0).is_empty())
}

/// Registers the focus-lost auto-release on one canvas window.
pub fn install(canvas: &WebviewWindow) {
    let app = canvas.app_handle().clone();
    if app.try_state::<DrawerFocus>().is_none() {
        app.manage(DrawerFocus::default());
    }
    let window = canvas.clone();
    canvas.on_window_event(move |event| {
        if matches!(event, WindowEvent::Focused(false)) {
            let window = window.clone();
            // Let Win32 finish the focus transition before reading the foreground HWND.
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                let target = window.clone();
                let _ = window.run_on_main_thread(move || {
                    let Ok(hwnd) = target.hwnd() else { return };
                    if !foreground_window()
                        .is_some_and(|foreground| foreground.is_window(hwnd.0 as isize))
                    {
                        release(&target, false);
                    }
                });
            });
        }
    });
}

pub fn activate(window: &WebviewWindow) -> Result<(), String> {
    let target = window.clone();
    window
        .run_on_main_thread(move || acquire(&target))
        .map_err(|error| error.to_string())
}

/// Takes the keyboard for a text field in this canvas's drawer. The HUD
/// window normally never activates (WS_EX_NOACTIVATE); the lease attaches to
/// the foreground thread, brings the window up, and remembers who had the
/// keyboard so it can be handed straight back when the person stops typing.
fn acquire(canvas: &WebviewWindow) {
    let Ok(hwnd) = canvas.hwnd() else { return };
    let hwnd = hwnd.0 as isize;
    let label = canvas.label().to_string();
    if !canvas.is_visible().unwrap_or(false) {
        return;
    }
    let state = canvas.state::<DrawerFocus>();
    {
        let mut leases = lock(&state.0);
        if leases.contains_key(&label) && foreground_window().is_some_and(|w| w.is_window(hwnd)) {
            return;
        }
        let origin = begin_text_focus(hwnd);
        leases.insert(label.clone(), Lease { origin });
    }

    let _ = canvas.set_focusable(true);
    set_hud_passive(hwnd, false);
    let _ = canvas.set_focus();
    if !foreground_window().is_some_and(|window| window.is_window(hwnd)) {
        release(canvas, false);
        return;
    }
    let _ = canvas.with_webview(|webview| {
        // WebView2 has a separate child window and owns the DOM focus target.
        let _ = unsafe {
            webview
                .controller()
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
        };
    });
}

fn release(canvas: &WebviewWindow, restore: bool) {
    let Ok(hwnd) = canvas.hwnd() else { return };
    let hwnd = hwnd.0 as isize;
    let label = canvas.label().to_string();
    let Some(state) = canvas.try_state::<DrawerFocus>() else {
        return;
    };
    let lease = lock(&state.0).remove(&label);
    let _ = canvas.set_focusable(false);
    set_hud_passive(hwnd, true);
    if restore {
        if let Some(lease) = lease {
            end_text_focus(lease.origin, hwnd);
        }
    }
}

/// Drops the lease of one canvas window without any window operation: used
/// when a drawer closes and its page unmounts.
pub fn release_screen(app: &AppHandle, label: &str) {
    let Some(state) = app.try_state::<DrawerFocus>() else {
        return;
    };
    let Some(window) = app.get_webview_window(label) else {
        lock(&state.0).remove(label);
        return;
    };
    let target = window.clone();
    let _ = window.run_on_main_thread(move || release(&target, true));
}

#[tauri::command]
pub fn set_drawer_input_focus(window: WebviewWindow, active: bool) -> Result<(), String> {
    if !window.label().starts_with(LABEL_PREFIX) {
        return Err("Only a HUD canvas can request keyboard focus.".into());
    }
    if active {
        activate(&window)
    } else {
        let target = window.clone();
        window
            .run_on_main_thread(move || release(&target, true))
            .map_err(|error| error.to_string())
    }
}
