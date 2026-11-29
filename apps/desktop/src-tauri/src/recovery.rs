//! WebView2 render-process crash/unresponsive recovery for HUD windows.
//! Hides the broken window immediately, schedules exponential-backoff reload
//! off the UI thread, and restores HUD style + visibility once Loaded(true).
#[cfg(windows)]
#[path = "recovery/windows.rs"]
mod platform;

use crate::position_windows;
use hud_core::recovery::{Finished, PageEvent, PageState, RECOVERY_LOAD_LIMIT};
use hud_core::HudStateManager;
use hud_platform_win::window::{apply_hud_window_style, is_fullscreen_busy};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, PoisonError,
    },
    thread,
    time::Instant,
};
use tauri::{AppHandle, Manager};

#[derive(Clone, Default)]
pub struct RecoveryTracker {
    pages: Arc<Mutex<HashMap<String, Arc<Mutex<PageState>>>>>,
    recoveries: Arc<AtomicU64>,
}

impl RecoveryTracker {
    pub fn count(&self) -> u64 {
        self.recoveries.load(Ordering::Relaxed)
    }

    fn page(&self, label: &str) -> Arc<Mutex<PageState>> {
        let mut map = self.pages.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(
            map.entry(label.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(PageState::default()))),
        )
    }
}

pub fn watch_window(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
    label: &str,
    manager: HudStateManager,
    tracker: RecoveryTracker,
) {
    let page = tracker.page(label);
    let app_cb = app.clone();
    let label_cb = label.to_string();
    let on_event: Arc<dyn Fn(PageEvent) + Send + Sync> = Arc::new(move |event: PageEvent| {
        let app_bg = app_cb.clone();
        let label_bg = label_cb.clone();
        let mgr_bg = manager.clone();
        let page_bg = Arc::clone(&page);
        let tracker_bg = tracker.clone();
        thread::spawn(move || match event {
            PageEvent::Lost(reason) => {
                handle_lost(&app_bg, &label_bg, &mgr_bg, &page_bg, &tracker_bg, reason)
            }
            PageEvent::Loaded(success) => {
                handle_loaded(&app_bg, &label_bg, &mgr_bg, &page_bg, &tracker_bg, success)
            }
        });
    });

    if let Err(err) = platform::watch_page(window, on_event) {
        tracing::warn!("WebView2 crash watch registration failed for {label}: {err}");
    }
}

fn handle_lost(
    app: &AppHandle,
    label: &str,
    _manager: &HudStateManager,
    page: &Mutex<PageState>,
    tracker: &RecoveryTracker,
    reason: &str,
) {
    let mut reason = reason;
    loop {
        let wait = {
            let mut guard = page.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(wait) = guard.lose(Instant::now()) else {
                return;
            };
            if let Some(win) = app.get_webview_window(label) {
                if label == "hud-drawer" {
                    crate::drawer_focus::hide(&win);
                } else {
                    let _ = win.hide();
                }
            }
            wait
        };
        tracing::warn!(
            "WebView2 window {label} {reason}; reloading in {}s",
            wait.as_secs()
        );
        thread::sleep(wait);
        let attempt = {
            let mut guard = page.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(attempt) = guard.start_reload() else {
                return;
            };
            attempt
        };
        let reloaded = app
            .get_webview_window(label)
            .ok_or_else(|| "window missing".to_string())
            .and_then(|win| win.reload().map_err(|e| e.to_string()));
        if let Err(err) = reloaded {
            tracing::warn!("WebView2 reload failed for {label}: {err}");
            reason = "reload failed";
            continue;
        }
        thread::sleep(RECOVERY_LOAD_LIMIT);
        let guard = page.lock().unwrap_or_else(PoisonError::into_inner);
        if !guard.overdue(attempt) {
            return;
        }
        let _ = tracker;
        reason = "load timed out";
    }
}

fn handle_loaded(
    app: &AppHandle,
    label: &str,
    manager: &HudStateManager,
    page: &Mutex<PageState>,
    tracker: &RecoveryTracker,
    success: bool,
) {
    let finished = {
        let mut guard = page.lock().unwrap_or_else(PoisonError::into_inner);
        guard.finish(success, Instant::now())
    };
    match finished {
        Finished::Ignored => return,
        Finished::Failed => {
            handle_lost(app, label, manager, page, tracker, "reload failed");
            return;
        }
        Finished::Back => {}
    }

    tracker.recoveries.fetch_add(1, Ordering::Relaxed);
    let cfg = manager.config();
    position_windows(app, &cfg, manager.is_rail_collapsed());
    if let Some(win) = app.get_webview_window(label) {
        if let Ok(hwnd) = win.hwnd() {
            apply_hud_window_style(hwnd.0 as isize);
        }
        let fs_busy = cfg.hide_on_fullscreen && is_fullscreen_busy();
        if !fs_busy {
            if label.starts_with("hud-rail") {
                let _ = win.show();
            } else if label == "hud-drawer" {
                let snap = manager.snapshot();
                if cfg.drawer_pinned || !snap.approvals.is_empty() {
                    let _ = win.show();
                }
            }
        }
    }
}
