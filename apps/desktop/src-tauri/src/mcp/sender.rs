use hud_core::{AgentKind, SessionSource, SessionStatus, SessionView};
use hud_platform_win::jump_back::snapshot_processes;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct CallContext {
    pub client_hint: Option<AgentKind>,
    pub codex_thread: Option<String>,
    pub codex_turn: Option<String>,
    pub antigravity_cascade: Option<String>,
    pub claude_session: Option<String>,
    #[serde(default)]
    pub kimi_session: Option<String>,
    pub configured_session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed_token: Option<String>,
    pub relay_pid: u32,
}

impl CallContext {
    pub(super) fn from_relay() -> Self {
        let client_hint = std::env::args().skip(2).collect::<Vec<_>>().windows(2)
            .find_map(|pair| (pair[0] == "--client").then(|| parse_client(&pair[1])).flatten());
        Self {
            client_hint,
            claude_session: std::env::var("CLAUDE_CODE_SESSION_ID").ok().filter(|id| valid_id(id)),
            kimi_session: std::env::var("KIMI_CODE_SESSION_ID").ok().filter(|id| plain_id(id)),
            configured_session: std::env::var("AGENT_HUD_SESSION_ID").ok().filter(|id| valid_id(id)),
            managed_token: std::env::var("AGENT_HUD_MANAGED_TOKEN").ok().filter(|id| valid_id(id)),
            relay_pid: std::process::id(),
            ..Self::default()
        }
    }

    pub(super) fn apply_metadata(&mut self, meta: &Value) {
        let get = |fields: &[&str]| fields.iter().find_map(|field| meta[*field].as_str()
            .filter(|id| valid_id(id)).map(str::to_owned));
        let turn = match &meta["x-codex-turn-metadata"] {
            Value::String(raw) if raw.len() < 4096 => serde_json::from_str::<Value>(raw).ok(),
            Value::Object(_) => Some(meta["x-codex-turn-metadata"].clone()),
            _ => None,
        };
        let turn_field = |field: &str| turn.as_ref().and_then(|turn| turn[field].as_str())
            .filter(|id| valid_id(id)).map(str::to_owned);
        self.antigravity_cascade = get(&["antigravity.google/conversation_id", "conversationId", "cascadeId", "antigravity/conversationId"]);
        self.codex_thread = turn_field("thread_id").or_else(|| get(&["openai/threadId", "openai/thread_id", "codexThreadId", "codex_thread_id", "codex/threadId"]))
            .or_else(|| self.antigravity_cascade.is_none().then(|| get(&["threadId", "thread_id"])).flatten());
        self.codex_turn = turn_field("turn_id").or_else(|| get(&["turnId", "codex/turnId", "turn_id"]));
    }

    pub(super) fn identify<'a>(&self, sessions: &'a [SessionView]) -> Result<&'a SessionView, String> {
        let eligible = |session: &&SessionView| session.source != SessionSource::Simulated &&
            self.client_hint.is_none_or(|hint| same_client(hint, session.agent));
        if let Some(session) = [
            (Some(AgentKind::Codex), self.codex_thread.as_deref()),
            (Some(AgentKind::Antigravity), self.antigravity_cascade.as_deref()),
            (self.client_hint, self.configured_session.as_deref()),
        ].into_iter().find_map(|(agent, id)| id.and_then(|id| sessions.iter().filter(eligible)
            .find(|session| agent.is_none_or(|expected| same_client(expected, session.agent)) && same_id(session, id)))) {
            return Ok(session);
        }
        if let Some(kimi) = self.kimi_session.as_deref() {
            for id in [format!("kimi:kap:{kimi}"), format!("{kimi}:main")] {
                if let Some(session) = sessions.iter().filter(eligible).find(|row| row.agent == AgentKind::Kimi && same_id(row, &id)) {
                    return Ok(session);
                }
            }
        }

        let mut pid = self.relay_pid;
        let processes: HashMap<_, _> = snapshot_processes().into_iter().map(|entry| (entry.pid, entry.parent_pid)).collect();
        for _ in 0..8 {
            let Some(parent) = processes.get(&pid).copied().filter(|parent| *parent != 0) else { break };
            pid = parent;
            let mut matching = sessions.iter().filter(eligible).filter(|session| session.pid == Some(pid));
            if let Some(first) = matching.next() {
                let others: Vec<_> = matching.collect();
                if others.is_empty() { return Ok(first); }
                let mut active = std::iter::once(first).chain(others).filter(|session| matches!(session.status,
                    SessionStatus::Running | SessionStatus::WaitingApproval | SessionStatus::WaitingInput));
                if let (Some(active), None) = (active.next(), active.next()) { return Ok(active); }
                return Err("Several sessions share this client process. Agent HUD could not identify the sender.".into());
            }
        }

        if let Some(session) = self.claude_session.as_deref().and_then(|id| sessions.iter().filter(eligible)
            .find(|session| session.agent == AgentKind::ClaudeCode && same_id(session, id))) {
            return Ok(session);
        }
        Err("Agent HUD could not identify your session. Run the client with its Agent HUD hooks or per-session MCP environment configured.".into())
    }
}

pub(super) fn parse_client(client: &str) -> Option<AgentKind> {
    match client {
        "claude" | "claude-desktop" => Some(AgentKind::ClaudeCode),
        "kimi-desktop" => Some(AgentKind::Kimi),
        "antigravity-cli" | "antigravity-ide" => Some(AgentKind::Antigravity),
        _ => client.parse().ok(),
    }
}

pub(super) fn client_id(agent: AgentKind) -> &'static str {
    match agent {
        AgentKind::ClaudeCode => "claude",
        _ => agent.cli_arg(),
    }
}

pub(super) fn same_client(a: AgentKind, b: AgentKind) -> bool {
    a == b || matches!((a,b),
        (AgentKind::Trae, AgentKind::TraeCn) | (AgentKind::TraeCn, AgentKind::Trae) |
        (AgentKind::Qoder, AgentKind::QoderCn) | (AgentKind::QoderCn, AgentKind::Qoder))
}

pub(super) fn same_id(session: &SessionView, id: &str) -> bool {
    if session.id == id { return true; }
    let prefix = format!("{}:", client_id(session.agent));
    session.id.strip_prefix(&prefix).unwrap_or(&session.id) == id.strip_prefix(&prefix).unwrap_or(id)
}

pub(super) fn valid_id(id: &str) -> bool {
    (1..=180).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
}

pub(super) fn plain_id(value: &str) -> bool {
    valid_id(value) && !value.contains(':')
}
