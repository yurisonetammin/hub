use super::{chain, clients, sender::client_id, McpHost};
use hud_core::{AgentKind, SessionSource, SessionView};
use serde_json::{json, Value};

impl McpHost {
    pub(super) fn list(&self, sessions: &[SessionView], sender: Option<&SessionView>) -> Value {
        let preferences = self.preferences();
        let rows: Vec<_> = sessions.iter().filter(|session| session.parent_session_id.is_none() && session.source != SessionSource::Simulated)
            .take(100).map(|session| {
                let allowed = preferences.allows(client_id(session.agent));
                let (reachable, reason) = clients::reachability(&self.0.directory, session, allowed);
                let (steerable, steer_reason) = chain::steer_reason(session, reachable);
                json!({"id":session.id,"client":client_id(session.agent),"title":session.title,"cwd":session.cwd,
                    "status":session.status,"model":session.model,"reachable":reachable,"reason":reason,
                    "steerable":steerable,"steerReason":steer_reason,"me":sender.is_some_and(|from| from.id == session.id)})
            }).collect();
        let start_folders: serde_json::Map<String, Value> = clients::START_CLIENTS.iter().filter(|client| clients::can_start(&self.0.directory, **client))
            .map(|client| {
                let mut folders = chain::offered_folders(sessions, *client, sender);
                if *client == AgentKind::DeepSeek {
                    for folder in clients::addons::workspace_folders() {
                        if !folders.contains(&folder) && folders.len() < 10 { folders.push(folder); }
                    }
                }
                (client_id(*client).to_owned(), json!({
                    "folders": folders,
                    "withoutFolder": true,
                    "app": clients::desktop_app(&self.0.directory, *client),
                }))
            }).collect();
        json!({"sessions":rows,"startFolders":start_folders,"passLimit":preferences.limit,
            "sendsAs": if preferences.as_user { "user" } else { "labelled" }})
    }}
