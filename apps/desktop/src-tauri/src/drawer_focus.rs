use hud_platform_win::window::{
    begin_text_focus, end_text_focus, foreground_window, set_hud_passive, TextFocusOrigin,
};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow, WindowEvent};
use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC;

const LABEL: &str = "hud-drawer";

#[derive(Default)]
struct DrawerFocus(Mutex<Option<Lease>>);

struct Lease {
    /// The window that held the keyboard before the HUD borrowed it.
    origin: Option<TextFocusOrigin>,
}

pub fn is_active(app: &AppHandle) -> bool {
    app.try_state::<DrawerFocus>()
        .is_some_and(|state| state.0.lock().unwrap().is_some())
}

pub fn install(drawer: &WebviewWindow) {
    let app = drawer.app_handle().clone();
    app.manage(DrawerFocus::default());
    let window = drawer.clone();
    drawer.on_window_event(move |event| {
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

pub fn activate_drawer(app: &AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window(LABEL)
        .ok_or("HUD drawer unavailable")?;
    let target = window.clone();
    window
        .run_on_main_thread(move || acquire(&target))
        .map_err(|error| error.to_string())
}

/// Takes the keyboard for a drawer text field. The HUD window normally never
/// activates (WS_EX_NOACTIVATE); the lease attaches to the foreground
/// thread, brings the drawer up, and remembers who had the keyboard so it
/// can be handed straight back when the person stops typing.
fn acquire(drawer: &WebviewWindow) {
    let Ok(hwnd) = drawer.hwnd() else { return };
    let hwnd = hwnd.0 as isize;
    if !drawer.is_visible().unwrap_or(false) {
        return;
    }
    let state = drawer.state::<DrawerFocus>();
    {
        let mut lease = state.0.lock().unwrap();
        if lease.is_some() && foreground_window().is_some_and(|w| w.is_window(hwnd)) {
            return;
        }
        let origin = begin_text_focus(hwnd);
        *lease = Some(Lease { origin });
    }

    let _ = drawer.set_focusable(true);
    set_hud_passive(hwnd, false);
    let _ = drawer.set_focus();
    if !foreground_window().is_some_and(|window| window.is_window(hwnd)) {
        release(drawer, false);
        return;
    }
    let _ = drawer.with_webview(|webview| {
        // WebView2 has a separate child window and owns the DOM focus target.
        let _ = unsafe {
            webview
                .controller()
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
        };
    });
}

fn release(drawer: &WebviewWindow, restore: bool) {
    let Some(state) = drawer.try_state::<DrawerFocus>() else {
        return;
    };
    let lease = state.0.lock().unwrap().take();
    let _ = drawer.set_focusable(false);
    if let Ok(hwnd) = drawer.hwnd() {
        let hwnd = hwnd.0 as isize;
        set_hud_passive(hwnd, true);
        if restore {
            if let Some(lease) = lease {
                end_text_focus(lease.origin, hwnd);
            }
        }
    }
}

pub fn hide(drawer: &WebviewWindow) {
    let target = drawer.clone();
    let _ = drawer.run_on_main_thread(move || {
        release(&target, true);
        let _ = target.hide();
    });
}

#[tauri::command]
pub fn set_drawer_input_focus(window: WebviewWindow, active: bool) -> Result<(), String> {
    if window.label() != LABEL {
        return Err("Only the HUD drawer can request keyboard focus.".into());
    }
    if active {
        activate_drawer(window.app_handle())
    } else {
        let target = window.clone();
        window
            .run_on_main_thread(move || release(&target, true))
            .map_err(|error| error.to_string())
    }
}
