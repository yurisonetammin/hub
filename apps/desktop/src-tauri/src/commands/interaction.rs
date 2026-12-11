use crate::AppSharedState;
use hud_core::AgentKind;
use hud_l10n::tr;
use hud_platform_win::{
    deep_link,
    jump_back::jump_to_session,
    process::wake_codex_thread,
};
use tauri::{AppHandle, State};

/// Whether `id` is a token-shaped identifier a client's deep link accepts:
/// `bc-…` cloud agent ids, DeepSeek session ids, and the like. Long or
/// oddly-chactered ids never reach a URI handler.
fn is_link_token(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// The session's own deep link, when this machine can open it: the client's
/// registered URI scheme wakes the exact thread inside its app (and launches
/// the app when it is closed) instead of only raising a window. Unregistered
/// schemes never reach the shell, so the fuzzy window raise stands in.
fn session_deep_link(
    agent: AgentKind,
    session_id: &str,
    client_surface: Option<&str>,
    title: &str,
) -> Option<String> {
    let url = match agent {
        // As Open does, the link also launches the Codex desktop app when it
        // is closed.
        AgentKind::Codex
            if client_surface.is_none() || client_surface == Some("Desktop") || title == "Codex Desktop" =>
        {
            uuid::Uuid::parse_str(session_id)
                .ok()
                .map(|thread| format!("codex://threads/{thread}"))
        }
        // A Claude session living in the desktop app resumes by its link,
        // where the app registered the claude:// scheme.
        AgentKind::ClaudeCode
            if client_surface == Some("Desktop") =>
        {
            uuid::Uuid::parse_str(session_id)
                .ok()
                .map(|_| format!("claude://resume?session={session_id}"))
        }
        // A cloud Cursor agent opens in Cursor's Agents window by its `bc-`
        // id; local composers have no link and fall back to the window raise.
        AgentKind::Cursor if session_id.starts_with("bc-") => {
            is_link_token(session_id)
                .then(|| format!("cursor://anysphere.cursor-deeplink/agent?id={session_id}"))
        }
        // A DeepSeek Harness session, where its installer registered dsh://.
        AgentKind::DeepSeek if is_link_token(session_id) => {
            Some(format!("dsh://open?session={session_id}"))
        }
        _ => None,
    };
    url.filter(|url| deep_link::registered_url(url))
}

#[tauri::command]
pub fn jump_to_session_cmd(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    workspace: State<'_, crate::workspace::Workspace>,
    session_id: String,
    agent: Option<AgentKind>,
    cwd: Option<String>,
) -> Result<String, String> {
    let live = state.manager.get_session(&session_id);
    let resolved_agent = live
        .as_ref()
        .map(|s| s.agent)
        .or(agent)
        .ok_or_else(|| tr!("session.not_found"))?;
    let meta = state.manager.ledger_session_meta(resolved_agent, &session_id);
    let resolved_title = live
        .as_ref()
        .map(|s| s.title.clone())
        .or_else(|| meta.as_ref().and_then(|(t, _, _)| t.clone()))
        .unwrap_or_else(|| resolved_agent.label().to_string());
    let resolved_cwd = live
        .as_ref()
        .and_then(|s| s.cwd.clone())
        .or_else(|| cwd.filter(|c| !c.trim().is_empty()))
        .or_else(|| meta.as_ref().and_then(|(_, c, _)| c.clone()));
    let resolved_surface = live
        .as_ref()
        .and_then(|s| s.client_surface.clone())
        .or_else(|| meta.as_ref().and_then(|(_, _, surf)| surf.clone()));
    let pid = live.as_ref().and_then(|s| s.pid);

    if let Some(chat) = session_id.strip_prefix("workspace-managed:") {
        workspace.focus_managed(&app, chat)?;
        return Ok(resolved_title);
    }
    if let Some(url) = session_deep_link(
        resolved_agent,
        &session_id,
        resolved_surface.as_deref(),
        &resolved_title,
    ) {
        if deep_link::open_session_url(&url).is_ok() {
            return Ok(resolved_title);
        }
    }
    if resolved_agent == AgentKind::Codex
        && (resolved_surface.is_none()
            || resolved_surface.as_deref() == Some("Desktop")
            || resolved_title == "Codex Desktop")
    {
        if let Ok(thread) = uuid::Uuid::parse_str(&session_id) {
            if wake_codex_thread(thread) {
                return Ok(resolved_title);
            }
        }
    }
    jump_to_session(pid, resolved_cwd.as_deref(), resolved_agent)
}

#[tauri::command]
pub fn dismiss_reply_preview(
    state: State<'_, AppSharedState>,
    session_id: String,
    reply_id: String,
) -> bool {
    state.manager.dismiss_reply_preview(&session_id, &reply_id)
}
