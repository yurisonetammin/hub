use super::{chain, clients, sender::client_id, McpHost};
use hud_core::{SessionSource, SessionView};
use serde_json::{json, Value};

impl McpHost {
    pub(crate) fn workspace_attention(&self) -> std::collections::HashMap<String, &'static str> {
        self.0.manager.snapshot().sessions.into_iter()
            .filter(|session| session.parent_session_id.is_none() && !session.id.starts_with("workspace-managed:"))
            .filter_map(|session| {
                let activity = match session.status {
                    hud_core::SessionStatus::WaitingApproval => "native_approval",
                    hud_core::SessionStatus::WaitingInput => "native_input",
                    _ if session.pending_approval_count > 0 => "native_approval",
                    _ => return None,
                };
                Some((session.id, activity))
            }).collect()
    }

    pub(crate) fn workspace_cwd(&self, id: &str) -> Result<String, String> {
        let sessions = self.delivery_sessions();
        let session = chain::resolve_target(&sessions, id)?;
        if session.id != id || session.parent_session_id.is_some() || session.id.starts_with("workspace-managed:") {
            return Err("This session cannot be used by the workbench.".into());
        }
        session.cwd.clone().ok_or_else(|| "The conversation's working directory is unavailable.".into())
    }

    pub(crate) fn focus_workspace_session(&self, id: &str) -> Result<(), String> {
        let sessions = self.delivery_sessions();
        let session = chain::resolve_target(&sessions, id)?;
        if session.agent == hud_core::AgentKind::Codex {
            if let Ok(thread) = uuid::Uuid::parse_str(&session.id) {
                if hud_platform_win::process::open_codex_thread(thread) {
                    return Ok(());
                }
            }
        }
        hud_platform_win::jump_back::jump_to_session(session.pid, session.cwd.as_deref(), session.agent).map(|_| ())
    }

    pub(super) fn list(&self, sessions: &[SessionView], sender: Option<&SessionView>) -> Value {
        let preferences = self.preferences();
        let config = self.0.manager.config();
        let saved = |id: &str| config.client_prefs.get(id).and_then(|pref| pref.program_path.clone());
        let rows: Vec<_> = sessions.iter().filter(|session| session.parent_session_id.is_none() && session.source != SessionSource::Simulated)
            .take(100).map(|session| {
                let allowed = self.delivery_enabled(session, &preferences);
                let (reachable, reason) = clients::reachability(&self.0.directory, session, allowed, &preferences);
                let pin = clients::pinned_route(session, &preferences);
                let (steerable, steer_reason) = if allowed && !clients::permits_steer(session, &preferences) {
                    (false, "The pinned delivery route does not steer this session.")
                } else if allowed && pin == Some(super::preferences::Route::CodexOwner) {
                    chain::steer_reason(session, None)
                } else {
                    chain::steer_reason(session, reachable)
                };
                let id = hud_core::clients::client_id(session.agent, session.client_surface.as_deref());
                let install = hud_core::clients::installation_cached(id, saved(id).as_deref());
                let findings = hud_core::clients::with_session_findings(&install, clients::session_findings(session, reachable, reason, &preferences));
                json!({"id":session.id,"client":client_id(session.agent),"title":session.title,"cwd":session.cwd,
                    "status":session.status,"model":session.model,"surface":session.client_surface,"reachable":reachable,"reason":reason,
                    "steerable":steerable,"steerReason":steer_reason,"pinnedRoute":pin,"me":sender.is_some_and(|from| from.id == session.id),
                    "program":install.selected,"programSource":install.selected_source,"programInstalled":install.installed,
                    "openProgram":install.open_program,"startProgram":install.start_program,"findings":findings})
            }).collect();
        let start_folders: serde_json::Map<String, Value> = clients::START_CLIENTS.iter()
            .filter(|client| **client != hud_core::AgentKind::Kimi || preferences.kimi_desktop_delivery)
            .filter(|client| **client != hud_core::AgentKind::Antigravity || preferences.antigravity_delivery)
            .filter(|client| preferences.allows(client_id(**client)))
            .filter(|client| clients::can_start(&self.0.directory, **client))
            .map(|client| {
                let folders = chain::offered_folders(&preferences.start_folders, sender);
                let id = clients::start_id(*client);
                let install = hud_core::clients::installation_cached(id, saved(id).as_deref());
                (id.to_owned(), json!({
                    "folders": folders,
                    "withoutFolder": true,
                    "app": clients::desktop_app(&self.0.directory, *client),
                    "program":install.selected,"programSource":install.selected_source,"programVersion":install.version,
                    "openProgram":install.open_program,"startProgram":install.start_program,
                }))
            }).collect();
        json!({"sessions":rows,"startFolders":start_folders,"passLimit":preferences.limit,
            "sendsAs": if preferences.as_user { "user" } else { "labelled" }})
    }

    /// The session-side answers for one client card, so the settings page and
    /// `list_sessions` read the same three findings: reaching a session,
    /// sending to this client and stopping a turn of it.
    pub(crate) fn card_findings(&self, client: &hud_core::clients::ClientDef, sessions: &[SessionView]) -> Vec<hud_core::clients::Finding> {
        let prefs = self.preferences();
        let allowed = prefs.allows(client_id(client.agent))
            && hud_core::clients::client_enabled(&self.0.manager.config(), client.id);
        clients::client_findings(&self.0.directory, client, sessions, allowed, &prefs)
    }
}
