use crate::AppSharedState;
use hud_core::AgentKind;
use hud_l10n::tr;
use hud_platform_win::{jump_back::jump_to_session, process::open_codex_thread};
use tauri::State;

#[tauri::command]
pub fn jump_to_session_cmd(
    state: State<'_, AppSharedState>,
    session_id: String,
) -> Result<String, String> {
    let session = state
        .manager
        .get_session(&session_id)
        .ok_or_else(|| tr!("session.not_found"))?;
    if session.agent == AgentKind::Codex
        && (session.client_surface.as_deref() == Some("Desktop")
            || session.title == "Codex Desktop")
    {
        if let Ok(thread) = uuid::Uuid::parse_str(&session_id) {
            if open_codex_thread(thread) {
                return Ok(session.title);
            }
        }
    }
    jump_to_session(session.pid, session.cwd.as_deref(), session.agent)
}

#[tauri::command]
pub fn dismiss_reply_preview(
    state: State<'_, AppSharedState>,
    session_id: String,
    reply_id: String,
) -> bool {
    state.manager.dismiss_reply_preview(&session_id, &reply_id)
}
