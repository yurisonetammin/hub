pub(super) mod addons;
mod antigravity;
pub(super) mod claude;
pub(super) mod codex;
mod codex_rpc;

use super::sender::client_id;
use hud_core::{AgentKind, SessionView};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub(super) const START_CLIENTS: &[AgentKind] = &[AgentKind::Codex, AgentKind::ClaudeCode, AgentKind::Antigravity, AgentKind::DeepSeek];

pub(super) struct Outcome {
    pub state: &'static str,
    pub reason: Option<String>,
    pub session: Option<String>,
    pub turn: Option<String>,
}

impl Outcome {
    pub fn success(state: &'static str) -> Self {
        Self { state, reason: None, session: None, turn: None }
    }

    pub fn failed(reason: impl Into<String>) -> Self {
        Self { reason: Some(reason.into()), ..Self::success("failed") }
    }

    pub fn uncertain(reason: impl Into<String>) -> Self {
        Self { reason: Some(reason.into()), ..Self::success("uncertain") }
    }

    pub fn in_session(mut self, session: String) -> Self {
        self.session = Some(session);
        self
    }
}

pub(super) fn send(data: &Path, target: &SessionView, id: &str, text: &str, steer: bool, as_user: bool, model: Option<&str>) -> Outcome {
    match target.agent {
        AgentKind::Codex if steer => codex::steer(&target.id, id, text),
        AgentKind::Codex => codex::send(target, id, text),
        AgentKind::ClaudeCode => claude::send(data, &target.id, id, text, as_user),
        AgentKind::Antigravity => antigravity::send(&target.id, text),
        client if addons::CLIENTS.contains(&client) => addons::send(data, client, &target.id, id, text, steer, model),
        _ if super::stop_mailbox::supports(target) => super::stop_mailbox::enqueue(data, target, id, text),
        _ => Outcome::failed("This client can connect to MCP, but has no registered native delivery route on Windows."),
    }
}

pub(super) fn start(data: &Path, agent: AgentKind, id: &str, folder: &Path, text: &str, model: Option<&str>, effort: Option<&str>) -> Outcome {
    match agent {
        AgentKind::Codex => codex::start(id, folder, text, model, effort),
        AgentKind::ClaudeCode => claude::start(data, folder, text, model),
        AgentKind::Antigravity => antigravity::start(folder, text, model),
        AgentKind::DeepSeek => addons::start(data, id, folder, text, model, effort),
        _ => Outcome::failed("This client cannot start a local session through Agent HUD."),
    }
}

pub(super) fn can_start(data: &Path, client: AgentKind) -> bool {
    match client {
        AgentKind::Codex => codex::executable().is_some(),
        AgentKind::ClaudeCode => claude::executable().is_some(),
        AgentKind::Antigravity => antigravity::running(),
        AgentKind::DeepSeek => addons::can_start(data),
        _ => false,
    }
}

pub(super) fn reachability(data: &Path, session: &SessionView, messages_on: bool) -> (Option<bool>, Option<&'static str>) {
    if !messages_on {
        return (Some(false), Some("Messages to this client are turned off."));
    }
    match session.agent {
        AgentKind::Codex if uuid::Uuid::parse_str(&session.id).is_err() => (Some(false), Some("Waiting for a Codex thread id.")),
        AgentKind::Codex if codex::executable().is_none() => (Some(false), Some("Codex CLI was not found.")),
        AgentKind::Codex if !codex::thread_open_for(session) && !codex::desktop_installed() => (None, Some("The Codex thread is not open and Codex Desktop is not installed.")),
        AgentKind::Codex => (Some(true), None),
        AgentKind::ClaudeCode if claude::checked_in(data, &session.id) => (Some(true), None),
        AgentKind::ClaudeCode => (Some(false), Some("This session has not checked in with the Agent HUD Claude Code plugin.")),
        AgentKind::Antigravity if antigravity::running() => (None, Some("The local service verifies this conversation on send.")),
        AgentKind::Antigravity => (Some(false), Some("Open Antigravity to receive messages.")),
        client if addons::CLIENTS.contains(&client) => {
            if addons::reachable(data, client, &session.id) {
                (Some(true), None)
            } else {
                (Some(false), Some("The session has not checked in with its Agent HUD delivery add-on."))
            }
        }
        _ if super::stop_mailbox::eligible(session) => (Some(true), Some("Messages enter on the session's next completion.")),
        _ if super::stop_mailbox::supports(session) => (Some(false), Some("The Windows completion hook has not reported this session.")),
        _ => (Some(false), Some("No native Windows delivery route is registered for this client.")),
    }
}

pub(super) fn models(data: &Path, client: AgentKind, sessions: &[SessionView]) -> Value {
    let listed = match client {
        AgentKind::Codex => codex::models(),
        AgentKind::ClaudeCode => claude::models(),
        AgentKind::Antigravity => antigravity::models(),
        AgentKind::DeepSeek => addons::models(data),
        _ => Err("The client has no model catalog.".into()),
    };
    let mut value = listed.unwrap_or_else(|reason| json!({"reason":reason,"models":[]}));
    value["client"] = json!(client_id(client));
    let desktop = client == AgentKind::Codex && codex::desktop_installed();
    value["atStart"] = json!(can_start(data, client) && !desktop);
    value["reasoningEffortAtStart"] = json!((client == AgentKind::Codex && can_start(data, client) && !desktop) || client == AgentKind::DeepSeek);
    value["perMessage"] = json!(client == AgentKind::DeepSeek);
    if value["default"].is_null() {
        value["lastObservedModel"] = json!(sessions.iter().filter(|session| session.agent == client)
            .max_by_key(|session| session.updated_at_ms).and_then(|session| session.model.as_deref()));
    }
    value
}

pub(super) fn desktop_app(data: &Path, client: AgentKind) -> bool {
    match client {
        AgentKind::Codex => codex::desktop_installed(),
        AgentKind::DeepSeek => addons::desktop_host(data),
        AgentKind::Antigravity => antigravity::running(),
        _ => false,
    }
}

fn path_executable(basename: &str, fallback: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).map(|directory| directory.join(basename)).chain(fallback)
        .find(|path| path.is_file())
}

pub(super) fn user_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)
}
