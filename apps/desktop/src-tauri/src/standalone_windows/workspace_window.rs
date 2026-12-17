use super::{build_view_url, build_window, focus_existing, WINDOW_OPEN_LOCK};
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Emitter};

static FOCUS_SEQ: AtomicU64 = AtomicU64::new(1);

const WORKSPACE_LABEL: &str = "hud-workspace";

pub(crate) fn open_workspace(app: &AppHandle) -> Result<(), String> {
    show_workspace_task(app, None)
}

pub(crate) fn show_workspace_task(app: &AppHandle, task: Option<&str>) -> Result<(), String> {
    let _guard = WINDOW_OPEN_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let seq = FOCUS_SEQ.fetch_add(1, Ordering::Relaxed);
    if focus_existing(app, WORKSPACE_LABEL) {
        if let Some(task) = task {
            let _ = app.emit_to(WORKSPACE_LABEL, "workspace://focus-task", serde_json::json!({"task": task, "seq": seq}));
        }
        return Ok(());
    }
    let mut url = build_view_url("workspace", "task", task);
    if task.is_some() { url.push_str(&format!("&seq={seq}")); }
    build_window(
        app, WORKSPACE_LABEL, url,
        format!("Agent HUD — {}", hud_l10n::tr("workspace.title")),
        (1200.0, 780.0), (720.0, 520.0), "Workspace",
    )
}

pub(crate) fn focus_workspace_chat(app: &AppHandle, chat: &str, room: &str) -> Result<(), String> {
    let _guard = WINDOW_OPEN_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    if focus_existing(app, WORKSPACE_LABEL) {
        let _ = app.emit_to(WORKSPACE_LABEL, "workspace://focus-chat", serde_json::json!({"chat": chat, "room": room}));
        return Ok(());
    }
    build_window(
        app, WORKSPACE_LABEL, build_view_url("workspace", "chat", Some(chat)),
        format!("Agent HUD — {}", hud_l10n::tr("workspace.title")),
        (1200.0, 780.0), (720.0, 520.0), "Workspace",
    )
}

pub(crate) fn spawn_open_workspace(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if let Err(err) = open_workspace(&app) {
            tracing::warn!("{err}");
        }
    });
}
