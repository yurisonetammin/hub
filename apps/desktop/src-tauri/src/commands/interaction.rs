use crate::AppSharedState;
use hud_core::AgentKind;
use hud_l10n::tr;
use hud_platform_win::{
    antigravity_nav,
    deep_link,
    jump_back::jump_to_session,
    process::wake_codex_thread,
};
use tauri::State;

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
            if client_surface == Some("Desktop") || title == "Codex Desktop" =>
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
    state: State<'_, AppSharedState>,
    session_id: String,
) -> Result<String, String> {
    let session = state
        .manager
        .get_session(&session_id)
        .ok_or_else(|| tr!("session.not_found"))?;
    // Antigravity has no URI scheme: a conversation is opened precisely
    // through its DevTools port, else the fuzzy window raise stands in.
    if session.agent == AgentKind::Antigravity {
        if let Ok(true) = antigravity_nav::open_session(&session_id) {
            return Ok(session.title);
        }
    }
    if let Some(url) = session_deep_link(
        session.agent,
        &session_id,
        session.client_surface.as_deref(),
        &session.title,
    ) {
        if deep_link::open_session_url(&url).is_ok() {
            return Ok(session.title);
        }
    }
    if session.agent == AgentKind::Codex
        && (session.client_surface.as_deref() == Some("Desktop")
            || session.title == "Codex Desktop")
    {
        if let Ok(thread) = uuid::Uuid::parse_str(&session_id) {
            // The wake link revives an idle thread in the running app; the
            // registered codex://threads link above already opened a closed
            // one, so this stays the distinct fallback.
            if wake_codex_thread(thread) {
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
