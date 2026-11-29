//! UI-surface watchers: display hotplug and fullscreen auto-hide. Split
//! from `lib.rs` for size. Display identity is persistent
//! (`windows-display:<device path>`), so replug and enumeration reorder
//! never strand a HUD on the wrong screen.
use crate::hud_screens;
use crate::position_windows;
use hud_core::HudStateManager;
use hud_platform_win::window::{enumerate_monitors, is_fullscreen_busy};
use tauri::{AppHandle, Manager};

/// Re-reconciles per-screen rails and the drawer when the monitor set
/// changes: new displays get rails, removed displays close theirs.
pub fn spawn_display_watcher(app: AppHandle, manager: HudStateManager) {
    tauri::async_runtime::spawn(async move {
        let mut last = String::new();
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let fingerprint = enumerate_monitors()
                .iter()
                .map(|m| {
                    format!(
                        "{}|{}|{}|{}|{}|{}",
                        m.screen_id, m.left, m.top, m.right, m.bottom, m.dpi_scale
                    )
                })
                .collect::<Vec<_>>()
                .join(";");
            if fingerprint != last {
                let is_first = last.is_empty();
                last = fingerprint;
                if is_first {
                    continue;
                }
                hud_screens::reconcile(&app, &manager);
                hud_screens::position_all(&app);
            }
        }
    });
}

/// Hides every HUD surface while a fullscreen app or presentation is busy,
/// and restores them (at their fixed frames) afterwards.
pub fn spawn_fullscreen_watcher(app: AppHandle, manager: HudStateManager) {
    tauri::async_runtime::spawn(async move {
        let mut hidden_by_fullscreen = false;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let cfg = manager.config();
            let busy = cfg.hide_on_fullscreen && is_fullscreen_busy();
            if busy && !hidden_by_fullscreen {
                for screen in manager.screens() {
                    if let Some(rail) = app.get_webview_window(&screen.window_label) {
                        let _ = rail.hide();
                    }
                    if screen.drawer_open {
                        let _ = manager.set_screen_drawer_open(&screen.screen_id, false);
                    }
                }
                hidden_by_fullscreen = true;
            } else if !busy && hidden_by_fullscreen {
                position_windows(&app, &cfg, manager.is_rail_collapsed());
                for screen in manager.screens() {
                    if let Some(rail) = app.get_webview_window(&screen.window_label) {
                        let _ = rail.show();
                    }
                }
                let snap = manager.snapshot();
                if cfg.drawer_pinned || !snap.approvals.is_empty() {
                    if let Some(screen) = manager.screens().into_iter().find(|s| s.is_target) {
                        let _ = manager.set_screen_drawer_open(&screen.screen_id, true);
                    }
                }
                hidden_by_fullscreen = false;
            }
        }
    });
}
