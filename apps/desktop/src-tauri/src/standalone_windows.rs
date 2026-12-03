//! Lazy-loaded standalone professional windows (`hud-settings` and
//! `hud-statistics`). Created on demand, focused if already open, and allowed
//! to destroy on close so idle HUD memory stays lean.
use hud_l10n::tr;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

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
    if translated == key {
        tr!(fallback_key)
    } else {
        translated
    }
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
    value
        .map(|raw| raw.trim().to_string())
        .filter(|trimmed| !trimmed.is_empty())
}

fn build_view_url(view: &str, param_name: &str, param_val: Option<&str>) -> String {
    match param_val {
        Some(val) if !val.is_empty() => {
            format!("index.html?view={view}&{param_name}={}", encode_query_value(val))
        }
        _ => format!("index.html?view={view}"),
    }
}

pub fn open_settings(app: &AppHandle, section: Option<String>) -> Result<(), String> {
    let _guard = WINDOW_OPEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let section = normalize_param(section);
    if let Some(window) = app.get_webview_window(SETTINGS_LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        if let Some(ref sec) = section {
            let _ = app.emit_to(SETTINGS_LABEL, SETTINGS_SECTION_EVENT, sec);
        }
        return Ok(());
    }

    let url = build_view_url("settings", "section", section.as_deref());
    let title = format!("Agent HUD — {}", tr_or("tray.open_settings", "drawer.tab_rules"));
    WebviewWindowBuilder::new(app, SETTINGS_LABEL, WebviewUrl::App(url.into()))
        .title(title)
        .inner_size(SETTINGS_W, SETTINGS_H)
        .min_inner_size(SETTINGS_MIN_W, SETTINGS_MIN_H)
        .center()
        .decorations(true)
        .resizable(true)
        .skip_taskbar(false)
        .always_on_top(false)
        .visible(true)
        .focused(true)
        .build()
        .map_err(|err| format!("Failed to open Settings window: {err}"))?;
    Ok(())
}

pub fn open_statistics(app: &AppHandle, tab: Option<String>) -> Result<(), String> {
    let _guard = WINDOW_OPEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tab = normalize_param(tab);
    if let Some(window) = app.get_webview_window(STATISTICS_LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        if let Some(ref tab_name) = tab {
            let _ = app.emit_to(STATISTICS_LABEL, STATISTICS_TAB_EVENT, tab_name);
        }
        return Ok(());
    }

    let url = build_view_url("statistics", "tab", tab.as_deref());
    let title = format!("Agent HUD — {}", tr_or("tray.open_statistics", "ledger.analytics"));
    WebviewWindowBuilder::new(app, STATISTICS_LABEL, WebviewUrl::App(url.into()))
        .title(title)
        .inner_size(STATISTICS_W, STATISTICS_H)
        .min_inner_size(STATISTICS_MIN_W, STATISTICS_MIN_H)
        .center()
        .decorations(true)
        .resizable(true)
        .skip_taskbar(false)
        .always_on_top(false)
        .visible(true)
        .focused(true)
        .build()
        .map_err(|err| format!("Failed to open Statistics window: {err}"))?;
    Ok(())
}

pub fn spawn_open_settings(app: AppHandle, section: Option<String>) {
    tauri::async_runtime::spawn(async move {
        if let Err(err) = open_settings(&app, section) {
            tracing::warn!("{err}");
        }
    });
}

pub fn spawn_open_statistics(app: AppHandle, tab: Option<String>) {
    tauri::async_runtime::spawn(async move {
        if let Err(err) = open_statistics(&app, tab) {
            tracing::warn!("{err}");
        }
    });
}

#[tauri::command]
pub async fn open_settings_window(app: AppHandle, section: Option<String>) -> Result<(), String> {
    open_settings(&app, section)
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
        assert_eq!(
            normalize_param(Some(" display ".to_string())),
            Some("display".to_string())
        );
    }
}
