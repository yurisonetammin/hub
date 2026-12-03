use super::catalog::by_id;
use super::catalog::F_AUTO;
use super::resolve::client_id;
use crate::protocol::{ApprovalInteraction, HudConfig, SessionView};

pub fn client_enabled(config: &HudConfig, id: &str) -> bool {
    config.client_prefs.get(id).map(|pref| pref.enabled).unwrap_or(true)
}

pub fn accepts_interaction(config: &HudConfig, id: &str, interaction: &ApprovalInteraction) -> bool {
    let _ = interaction;
    if !client_enabled(config, id) {
        return false;
    }
    let Some(client) = by_id(id) else {
        return true;
    };
    if client.flags & super::catalog::F_VENDOR_OFF != 0 || client.flags & super::catalog::F_ANSWER == 0 {
        return false;
    }
    config.client_prefs.get(id).and_then(|pref| pref.answer).unwrap_or(true)
}

pub fn client_safe_auto(config: &HudConfig, id: &str) -> bool {
    let Some(client) = by_id(id) else {
        return config.auto_approve_safe;
    };
    if client.flags & F_AUTO == 0 || client.flags & super::catalog::F_VENDOR_OFF != 0 {
        return false;
    }
    match config.client_prefs.get(id).and_then(|pref| pref.auto_approve) {
        Some(value) => value,
        None => config.auto_approve_safe,
    }
}

pub fn allow_notify(config: &HudConfig, agent: crate::protocol::AgentKind, surface: Option<&str>) -> bool {
    let id = client_id(agent, surface);
    if !client_enabled(config, id) {
        return false;
    }
    if config.client_prefs.get(id).and_then(|pref| pref.live) == Some(false) {
        return false;
    }
    config.client_prefs.get(id).and_then(|pref| pref.notify_done).unwrap_or(true)
}

pub fn hide_disabled(config: &HudConfig, sessions: &mut Vec<SessionView>) {
    sessions.retain_mut(|session| {
        let owner = client_id(session.agent, session.client_surface.as_deref());
        let pref = config.client_prefs.get(owner);
        if pref.and_then(|pref| pref.live) == Some(false) && session.pending_approval_count == 0 {
            session.status = crate::protocol::SessionStatus::Idle;
            session.activity.clear();
            session.active_tools.clear();
        }
        if pref.is_some_and(|pref| pref.live == Some(false) || pref.notify_done == Some(false)) {
            session.reply_preview = None;
        }
        client_enabled(config, owner)
    });
}
