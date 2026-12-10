use super::{clients, sender::client_id, CallContext, McpHost};
use hud_core::{AgentKind, SessionSource, SessionStatus, SessionView};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

const EPHEMERAL_TTL_MS: i64 = 30 * 60 * 1000;

#[derive(Default)]
pub(super) struct EphemeralCallers(Mutex<HashMap<String, SessionView>>);

impl EphemeralCallers {
    pub(super) fn snapshot(&self) -> Vec<SessionView> {
        let cutoff = chrono::Utc::now().timestamp_millis() - EPHEMERAL_TTL_MS;
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, view| view.updated_at_ms >= cutoff);
        guard.values().cloned().collect()
    }

    pub(super) fn register(&self, context: &CallContext) -> Option<SessionView> {
        let id = if let Some(configured) = context.configured_session.as_deref() {
            configured.to_owned()
        } else {
            let hint = context.client_hint?;
            format!("mcp:{}:{}", hint.cli_arg(), context.relay_pid)
        };
        let agent = context.client_hint.unwrap_or(AgentKind::OpenClaw);
        let now = chrono::Utc::now().timestamp_millis();
        let view = SessionView::new_base(
            id.clone(),
            agent,
            format!("{} (MCP)", agent.label()),
            None,
            Some(context.relay_pid),
            SessionStatus::Running,
            String::new(),
            SessionSource::Process,
            now,
        );
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(id, view.clone());
        Some(view)
    }
}

impl McpHost {
    pub(super) fn resolve_sender<'a>(
        &self,
        sessions: &'a mut Vec<SessionView>,
        context: &CallContext,
        tool: &str,
        args: &Value,
    ) -> Result<&'a SessionView, String> {
        if let Some((agent, id)) = clients::addons::caller(&self.0.directory, context, tool, args) {
            if let Some(pos) = sessions.iter().position(|s| s.agent == agent && super::sender::same_id(s, &id)) {
                return Ok(&sessions[pos]);
            }
            return Err("The add-on's session is no longer available in Agent HUD.".to_owned());
        }
        if context.identify(sessions).is_ok() {
            return context.identify(sessions);
        }
        let Some(ephemeral) = self.0.callers.register(context) else {
            return context.identify(sessions);
        };
        if let Some(pos) = sessions.iter().position(|s| s.id == ephemeral.id && client_id(s.agent) == client_id(ephemeral.agent)) {
            return Ok(&sessions[pos]);
        }
        sessions.push(ephemeral);
        Ok(sessions.last().expect("pushed ephemeral caller"))
    }

    pub(super) fn delivery_sessions(&self) -> Vec<SessionView> {
        let mut sessions = self.0.manager.snapshot().sessions;
        for observed in clients::addons::observed(&self.0.directory) {
            if let Some(session) = sessions.iter_mut().find(|s| s.agent == observed.agent && super::sender::same_id(s, &observed.id)) {
                session.pid = observed.pid.or(session.pid);
                if session.pending_approval_count == 0 && session.updated_at_ms <= observed.at {
                    session.status = observed.status;
                    session.updated_at_ms = observed.at;
                }
                continue;
            }
            sessions.push(SessionView::new_base(
                observed.id, observed.agent, observed.name.unwrap_or_else(|| observed.agent.label().to_owned()),
                observed.cwd, observed.pid, observed.status, String::new(), SessionSource::Hook, observed.at,
            ));
        }
        if self.preferences().kimi_desktop_delivery {
            sessions.extend(clients::kimi::observed());
        }
        sessions.extend(clients::acp::observed(&self.0.directory));
        for caller in self.0.callers.snapshot() {
            if !sessions.iter().any(|s| s.id == caller.id && client_id(s.agent) == client_id(caller.agent)) {
                sessions.push(caller);
            }
        }
        sessions.sort_by_key(|session| std::cmp::Reverse(session.updated_at_ms));
        sessions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use hud_core::HudStateManager;
    use serde_json::json;

    #[test]
    fn ephemeral_mcp_caller_sends_and_retrieves_reply_via_get_replies() {
        let temp = TempDir::new().unwrap();
        let manager = HudStateManager::new(Some(temp.path().join("config.json")), None, "hud-ephemeral-test");
        let host = McpHost::new(manager, temp.path().to_path_buf(), |_| {});
        let mut prefs = host.preferences();
        prefs.enabled = true;
        host.update_preferences(prefs).unwrap();

        let caller_ctx = CallContext {
            client_hint: Some(AgentKind::TeleAgent),
            configured_session: Some("tele-main-1".into()),
            relay_pid: 4242,
            ..CallContext::default()
        };
        let mut sessions = vec![SessionView::new_base(
            "deepseek:ds-1".into(), AgentKind::DeepSeek, "DS".into(), None, None,
            SessionStatus::Idle, String::new(), SessionSource::Hook, 1,
        )];
        let sender = host.resolve_sender(&mut sessions, &caller_ctx, "send_message", &json!({})).unwrap().clone();
        assert_eq!(sender.id, "tele-main-1");
        assert_eq!(sender.source, SessionSource::Process);
        assert_eq!(clients::reachability(&temp.path().join("mcp"), &sender, true, &host.preferences()).0, Some(false));

        // Even for a client that has cli_native (e.g. Goose / Qwen), Process source stays unreachable for push -> awaiting_pickup!
        let goose_ctx = CallContext {
            client_hint: Some(AgentKind::Qwen),
            configured_session: Some("qwen-mcp-1".into()),
            relay_pid: 5151,
            ..CallContext::default()
        };
        let mut list = host.delivery_sessions();
        let goose = host.resolve_sender(&mut list, &goose_ctx, "list_sessions", &json!({})).unwrap().clone();
        assert_eq!(clients::reachability(&temp.path().join("mcp"), &goose, true, &host.preferences()).0, Some(false));
    }
}
