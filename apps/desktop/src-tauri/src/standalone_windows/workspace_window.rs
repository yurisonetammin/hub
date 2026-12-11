use super::{build_view_url, build_window, focus_existing, WINDOW_OPEN_LOCK};
use tauri::{AppHandle, Emitter};

const WORKSPACE_LABEL: &str = "hud-workspace";

pub(crate) fn open_workspace(app: &AppHandle) -> Result<(), String> {
    show_workspace_task(app, None)
}

pub(crate) fn show_workspace_task(app: &AppHandle, task: Option<&str>) -> Result<(), String> {
    let _guard = WINDOW_OPEN_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    if focus_existing(app, WORKSPACE_LABEL) {
        if let Some(task) = task {
            let _ = app.emit_to(WORKSPACE_LABEL, "workspace://focus-task", task);
        }
        return Ok(());
    }
    build_window(
        app, WORKSPACE_LABEL, build_view_url("workspace", "task", task),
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
