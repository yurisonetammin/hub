//! Notification broadcast -> frontend chimes and native Windows toasts.

use hud_core::{HudStateManager, NotifyKind};
use hud_platform_win::notify::show_windows_toast;
use tauri::{AppHandle, Emitter};

pub fn spawn(app: AppHandle, manager: HudStateManager, fullscreen: fn() -> bool) {
    let mut notify_rx = manager.subscribe_notifications();
    tauri::async_runtime::spawn(async move {
        while let Ok(ev) = notify_rx.recv().await {
            let _ = app.emit("hud://notify", &ev);
            let cfg = manager.config();
            if cfg.toast_enabled && !cfg.dnd && !(cfg.hide_on_fullscreen && fullscreen()) {
                let drawer_visible = manager.screens().iter().any(|screen| screen.drawer_open);
                if ev.high_risk || !drawer_visible || ev.kind != NotifyKind::ApprovalRequested {
                    show_windows_toast(&ev.title, &ev.body);
                }
            }
        }
    });
}
