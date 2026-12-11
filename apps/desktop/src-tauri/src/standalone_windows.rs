//! Lazy-loaded standalone professional windows (`hud-settings` and
//! `hud-statistics`). Created on demand, focused if already open, and allowed
//! to destroy on close so idle HUD memory stays lean.
//!
//! Windows appearance lives here too: the native caption follows the page's
//! light or dark through DWM (upstream `6cf2ec6`), and the experimental Acrylic
//! backdrop can be switched for every HUD window from the Experimental pane.
use hud_core::AppearanceMode;
use hud_l10n::tr;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
mod workspace_window;
pub(crate) use workspace_window::{focus_workspace_chat, open_workspace, show_workspace_task, spawn_open_workspace};

static WINDOW_OPEN_LOCK: Mutex<()> = Mutex::new(());

pub const SETTINGS_LABEL: &str = "hud-settings";
pub const STATISTICS_LABEL: &str = "hud-statistics";
pub const SETTINGS_SECTION_EVENT: &str = "hud://settings-section";
pub const STATISTICS_TAB_EVENT: &str = "hud://statistics-tab";

const SETTINGS_W: f64 = 960.0;
const SETTINGS_H: f64 = 680.0;
const SETTINGS_MIN_W: f64 = 760.0;
const SETTINGS_MIN_H: f64 = 520.0;

const STATISTICS_W: f64 = 1080.0;
const STATISTICS_H: f64 = 740.0;
const STATISTICS_MIN_W: f64 = 840.0;
const STATISTICS_MIN_H: f64 = 560.0;

/// Looks up a dedicated localization key, falling back to an existing catalog
/// key until the dedicated key is populated in all locale files.
pub fn tr_or(key: &str, fallback_key: &str) -> String {
    let translated = tr!(key);
    if translated == key { tr!(fallback_key) } else { translated }
}

fn encode_query_value(value: &str) -> String {
    value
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

fn normalize_param(value: Option<String>) -> Option<String> {
    value.map(|raw| raw.trim().to_string()).filter(|t| !t.is_empty())
}

fn build_view_url(view: &str, param_name: &str, param_val: Option<&str>) -> String {
    match param_val {
        Some(val) if !val.is_empty() => {
            format!("index.html?view={view}&{param_name}={}", encode_query_value(val))
        }
        _ => format!("index.html?view={view}"),
    }
}

/// Windows DWM caption painting and the experimental Acrylic backdrop.
///
/// The bindings are declared locally on purpose: this crate's `windows-sys`
/// has no `Win32_Graphics_Dwm` feature and `Cargo.toml` is owned elsewhere.
/// This crate is Windows-only, so there is no non-Windows fallback.
mod dwm {
    use tauri::WebviewWindow;

    type Hwnd = *mut core::ffi::c_void;
    const DARK_MODE: u32 = 20; // DWMWA_USE_IMMERSIVE_DARK_MODE
    const BORDER_COLOR: u32 = 34;
    const CAPTION_COLOR: u32 = 35;
    const TEXT_COLOR: u32 = 36;
    const BACKDROP_TYPE: u32 = 38; // DWMWA_SYSTEMBACKDROP_TYPE
    const BACKDROP_NONE: u32 = 1;
    const BACKDROP_ACRYLIC: u32 = 3; // DWMSBT_TRANSIENTWINDOW
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_DISABLED: u32 = 0;
    const ACCENT_ACRYLIC: u32 = 4;

    #[repr(C)]
    struct AccentPolicy { state: u32, flags: u32, gradient: u32, animation: u32 }
    #[repr(C)]
    struct CompositionData { attribute: u32, data: Hwnd, size: u32 }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: Hwnd, attribute: u32, value: *const Hwnd, size: u32) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn SetWindowCompositionAttribute(hwnd: Hwnd, data: *mut CompositionData) -> i32;
    }

    /// Packs an RGB triple into a Win32 `COLORREF` (0x00BBGGRR).
    pub fn colorref(red: u32, green: u32, blue: u32) -> u32 {
        ((blue & 0xFF) << 16) | ((green & 0xFF) << 8) | (red & 0xFF)
    }

    /// The page ground (`--hud-bg`) the caption is painted with.
    pub fn ground(dark: bool) -> u32 {
        if dark { colorref(0x28, 0x28, 0x28) } else { colorref(0xF5, 0xF5, 0xF7) }
    }

    /// The page text colour (`--hud-text`) the caption label is painted with.
    pub fn ink(dark: bool) -> u32 {
        if dark { colorref(0xF5, 0xF5, 0xF7) } else { colorref(0x1D, 0x1D, 0x1F) }
    }

    unsafe fn set_attribute(hwnd: Hwnd, attribute: u32, value: u32) -> bool {
        DwmSetWindowAttribute(hwnd, attribute, std::ptr::from_ref(&value).cast(), 4) == 0
    }

    /// Paints the native caption in the page's own ground colour.
    pub fn paint_caption(window: &WebviewWindow, dark: bool) {
        let Ok(handle) = window.hwnd() else { return };
        let raw = handle.0 as isize;
        let _ = window.run_on_main_thread(move || unsafe {
            let hwnd = raw as Hwnd;
            set_attribute(hwnd, DARK_MODE, u32::from(dark));
            set_attribute(hwnd, CAPTION_COLOR, ground(dark));
            set_attribute(hwnd, TEXT_COLOR, ink(dark));
            set_attribute(hwnd, BORDER_COLOR, ground(dark));
        });
    }

    /// Turns the Acrylic system backdrop on or off. Windows before 11 22H2
    /// reject `DWMWA_SYSTEMBACKDROP_TYPE`, so the composition attribute is the
    /// fallback. Returns whether either path accepted the change.
    pub fn set_acrylic(window: &WebviewWindow, enabled: bool) -> bool {
        let Ok(handle) = window.hwnd() else { return false };
        let raw = handle.0 as isize;
        let (tx, rx) = std::sync::mpsc::channel();
        let sent = window.run_on_main_thread(move || {
            let applied = unsafe {
                let hwnd = raw as Hwnd;
                let backdrop = if enabled { BACKDROP_ACRYLIC } else { BACKDROP_NONE };
                let mut ok = set_attribute(hwnd, BACKDROP_TYPE, backdrop);
                if !ok {
                    let mut policy = AccentPolicy {
                        state: if enabled { ACCENT_ACRYLIC } else { ACCENT_DISABLED },
                        flags: 2,
                        gradient: 0x99_00_00_00,
                        animation: 0,
                    };
                    let mut data = CompositionData {
                        attribute: WCA_ACCENT_POLICY,
                        data: std::ptr::from_mut(&mut policy).cast(),
                        size: core::mem::size_of::<AccentPolicy>() as u32,
                    };
                    ok = SetWindowCompositionAttribute(hwnd, &mut data) != 0;
                }
                ok
            };
            let _ = tx.send(applied);
        });
        if sent.is_err() { return false; }
        rx.recv().unwrap_or(false)
    }
}

/// The appearance the page is painted with: the configured mode when it is
/// explicit, otherwise whatever the OS reports for this window.
fn resolve_dark(mode: Option<AppearanceMode>, os_dark: bool) -> bool {
    match mode {
        Some(AppearanceMode::Dark) => true,
        Some(AppearanceMode::Light) => false,
        _ => os_dark,
    }
}

fn window_is_dark(app: &AppHandle, window: &WebviewWindow) -> bool {
    let mode = app
        .try_state::<crate::AppSharedState>()
        .map(|state| state.manager.config().appearance);
    resolve_dark(mode, matches!(window.theme(), Ok(tauri::Theme::Dark)))
}

/// Repaints the native caption only. `set_theme` is deliberately not called
/// here: it can raise `ThemeChanged` again and loop.
fn sync_caption(app: &AppHandle, window: &WebviewWindow) {
    dwm::paint_caption(window, window_is_dark(app, window));
}

fn watch_theme(app: &AppHandle, window: &WebviewWindow) {
    let app = app.clone();
    let watched = window.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::ThemeChanged(_) | WindowEvent::Focused(true)) {
            sync_caption(&app, &watched);
        }
    });
}

fn adopt_window(app: &AppHandle, label: &str) {
    if let Some(window) = app.get_webview_window(label) {
        let dark = window_is_dark(app, &window);
        let theme = if dark { tauri::Theme::Dark } else { tauri::Theme::Light };
        let _ = window.set_theme(Some(theme));
        sync_caption(app, &window);
        watch_theme(app, &window);
    }
}

#[derive(serde::Serialize)]
pub struct AcrylicResult {
    applied: usize,
    total: usize,
}

fn apply_acrylic(app: &AppHandle, enabled: bool) -> AcrylicResult {
    let windows = app.webview_windows();
    let applied = windows.values().filter(|window| dwm::set_acrylic(window, enabled)).count();
    AcrylicResult { applied, total: windows.len() }
}

fn focus_existing(app: &AppHandle, label: &str) -> bool {
    let Some(window) = app.get_webview_window(label) else { return false };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    sync_caption(app, &window);
    true
}

fn build_window(
    app: &AppHandle,
    label: &str,
    url: String,
    title: String,
    size: (f64, f64),
    min: (f64, f64),
    what: &str,
) -> Result<(), String> {
    WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .title(title)
        .inner_size(size.0, size.1)
        .min_inner_size(min.0, min.1)
        .center()
        .decorations(true)
        .resizable(true)
        .skip_taskbar(false)
        .always_on_top(false)
        .visible(true)
        .focused(true)
        .build()
        .map_err(|err| format!("Failed to open {what} window: {err}"))?;
    adopt_window(app, label);
    Ok(())
}

pub fn open_settings(app: &AppHandle, section: Option<String>) -> Result<(), String> {
    let _guard = WINDOW_OPEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let section = normalize_param(section);
    if focus_existing(app, SETTINGS_LABEL) {
        if let Some(ref sec) = section {
            let _ = app.emit_to(SETTINGS_LABEL, SETTINGS_SECTION_EVENT, sec);
        }
        return Ok(());
    }
    let url = build_view_url("settings", "section", section.as_deref());
    let title = format!("Agent HUD — {}", tr_or("tray.open_settings", "drawer.tab_rules"));
    build_window(
        app, SETTINGS_LABEL, url, title,
        (SETTINGS_W, SETTINGS_H), (SETTINGS_MIN_W, SETTINGS_MIN_H), "Settings",
    )
}

pub fn open_statistics(app: &AppHandle, tab: Option<String>) -> Result<(), String> {
    let _guard = WINDOW_OPEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tab = normalize_param(tab);
    if focus_existing(app, STATISTICS_LABEL) {
        if let Some(ref tab_name) = tab {
            let _ = app.emit_to(STATISTICS_LABEL, STATISTICS_TAB_EVENT, tab_name);
        }
        return Ok(());
    }
    let url = build_view_url("statistics", "tab", tab.as_deref());
    let title = format!("Agent HUD — {}", tr_or("tray.open_statistics", "ledger.analytics"));
    build_window(
        app, STATISTICS_LABEL, url, title,
        (STATISTICS_W, STATISTICS_H), (STATISTICS_MIN_W, STATISTICS_MIN_H), "Statistics",
    )
}

pub fn spawn_open_settings(app: AppHandle, section: Option<String>) {
    tauri::async_runtime::spawn(async move {
        if let Err(err) = open_settings(&app, section) { tracing::warn!("{err}"); }
    });
}

pub fn spawn_open_statistics(app: AppHandle, tab: Option<String>) {
    tauri::async_runtime::spawn(async move {
        if let Err(err) = open_statistics(&app, tab) { tracing::warn!("{err}"); }
    });
}

#[tauri::command]
pub async fn open_settings_window(
    app: AppHandle,
    section: Option<String>,
    acrylic: Option<bool>,
) -> Result<Option<AcrylicResult>, String> {
    if let Some(enabled) = acrylic {
        return Ok(Some(apply_acrylic(&app, enabled)));
    }
    open_settings(&app, section).map(|()| None)
}

#[tauri::command]
pub async fn open_statistics_window(app: AppHandle, tab: Option<String>) -> Result<(), String> {
    open_statistics(&app, tab)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_clean_and_encoded_view_urls() {
        assert_eq!(build_view_url("settings", "section", None), "index.html?view=settings");
        assert_eq!(
            build_view_url("settings", "section", Some("display")),
            "index.html?view=settings&section=display"
        );
        assert_eq!(
            build_view_url("statistics", "tab", Some("sessions/detail")),
            "index.html?view=statistics&tab=sessions%2Fdetail"
        );
    }

    #[test]
    fn normalizes_empty_and_whitespace_params() {
        assert_eq!(normalize_param(None), None);
        assert_eq!(normalize_param(Some("   ".to_string())), None);
        assert_eq!(normalize_param(Some(" display ".to_string())), Some("display".to_string()));
    }

    #[test]
    fn the_caption_takes_the_pages_ground_and_ink_in_bgr() {
        assert_eq!(dwm::colorref(0x12, 0x34, 0x56), 0x0056_3412);
        assert_eq!(dwm::ground(true), 0x0028_2828);
        assert_eq!(dwm::ground(false), 0x00F7_F5F5);
        assert_eq!(dwm::ink(true), 0x00F7_F5F5);
        assert_eq!(dwm::ink(false), 0x001F_1D1D);
    }

    #[test]
    fn channel_order_survives_asymmetric_colours() {
        assert_ne!(dwm::colorref(0xFF, 0x00, 0x00), dwm::colorref(0x00, 0x00, 0xFF));
        assert_eq!(dwm::colorref(0xFF, 0x00, 0x00), 0x0000_00FF);
        assert_eq!(dwm::colorref(0x00, 0x00, 0xFF), 0x00FF_0000);
    }

    #[test]
    fn explicit_appearance_wins_and_system_follows_the_os() {
        assert!(resolve_dark(Some(AppearanceMode::Dark), false));
        assert!(!resolve_dark(Some(AppearanceMode::Light), true));
        // System, and a missing config, both follow the OS report.
        assert!(resolve_dark(Some(AppearanceMode::System), true));
        assert!(!resolve_dark(Some(AppearanceMode::System), false));
        assert!(resolve_dark(None, true));
        assert!(!resolve_dark(None, false));
    }
}
