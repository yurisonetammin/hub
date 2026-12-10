pub(super) mod acp;
pub(super) mod addons;
pub(super) mod antigravity;
pub(super) mod capabilities;
pub(super) mod claude;
pub(super) mod cli_native;
pub(super) mod codex;
mod codex_projects;
mod codex_rpc;
pub(super) mod kimi;
mod openclaw;

use super::preferences::{Preferences, Route};
use super::sender::client_id;
pub(super) use capabilities::{client_findings, reachability, route, session_findings, stoppable};
use hud_core::{AgentKind, SessionView};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub(super) const START_CLIENTS: &[AgentKind] = &[
    AgentKind::Codex,
    AgentKind::ClaudeCode,
    AgentKind::DeepSeek,
    AgentKind::Kimi,
    AgentKind::Antigravity,
    AgentKind::GeminiCli,
    AgentKind::Qwen,
    AgentKind::MuseCode,
    AgentKind::PrimeAgent,
];

pub(super) fn start_id(agent: AgentKind) -> &'static str {
    match agent {
        AgentKind::Kimi => "kimi-desktop",
        AgentKind::Antigravity => "antigravity-cli",
        _ => client_id(agent),
    }
}

#[derive(Debug, PartialEq)]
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

fn send_automatic(data: &Path, target: &SessionView, id: &str, text: &str, steer: bool, as_user: bool, model: Option<&str>, prefs: &Preferences) -> Outcome {
    match target.agent {
        AgentKind::Codex if steer => codex::steer(&target.id, id, text),
        AgentKind::Codex => codex::send(target, id, text),
        AgentKind::ClaudeCode => claude::send(data, &target.id, id, text, as_user),
        AgentKind::Antigravity if !prefs.antigravity_delivery => Outcome::failed("Experimental Antigravity delivery is turned off in Agent HUD settings."),
        AgentKind::Antigravity if acp::owns(data, AgentKind::Antigravity, &target.id) => acp::send(data, AgentKind::Antigravity, &target.id, text),
        AgentKind::Antigravity => antigravity::send(&target.id, text),
        AgentKind::Kimi if kimi::desktop(target) => {
            if prefs.kimi_desktop_delivery { kimi::send(&target.id, id, text) }
            else { Outcome::failed("Kimi Code Desktop delivery is turned off.") }
        }
        client if addons::CLIENTS.contains(&client) => {
            if addons::reachable(data, client, &target.id) || !cli_native::eligible(target) {
                addons::send(data, client, &target.id, id, text, steer, model)
            } else {
                cli_native::send(data, target, id, text)
            }
        }
        client if acp::owns(data, client, &target.id) => acp::send(data, client, &target.id, text),
        _ if super::stop_mailbox::eligible(target) => super::stop_mailbox::enqueue(data, target, id, text),
        _ if cli_native::eligible(target) => cli_native::send(data, target, id, text),
        _ => Outcome::failed("This client can connect to MCP, but has no registered native delivery route on Windows."),
    }
}

/// One message into one session over the route the person pinned for that
/// session's card, where they pinned one. A pinned route that cannot carry
/// this message is refused naming the choice; it is never handed to another
/// route (agenthub 43de5d25).
pub(super) fn send(data: &Path, target: &SessionView, id: &str, text: &str, steer: bool, as_user: bool, model: Option<&str>, prefs: &Preferences) -> Outcome {
    send_pinned(data, target, id, text, steer, as_user, model, prefs, pinned_route(target, prefs))
}

pub(super) fn pinned_route(target: &SessionView, prefs: &Preferences) -> Option<Route> {
    prefs.route_for(hud_core::clients::client_id(target.agent, target.client_surface.as_deref()))
}

fn route_problem(target: &SessionView, route: Route, steer: bool) -> Option<&'static str> {
    let card = hud_core::clients::client_id(target.agent, target.client_surface.as_deref());
    let Some(client) = hud_core::clients::by_id(card) else { return Some("Unknown client."); };
    if let Err(reason) = route.reaches(&client) {
        return Some(reason);
    }
    if steer && !route.steers(&client) {
        return Some("This route only takes queued messages.");
    }
    if !steer && !route.delivers(&client) {
        return Some("This route only inserts into a turn in progress.");
    }
    None
}

pub(super) fn permits_steer(target: &SessionView, prefs: &Preferences) -> bool {
    pinned_route(target, prefs).is_none_or(|route| route_problem(target, route, true).is_none())
}

fn send_pinned(data: &Path, target: &SessionView, id: &str, text: &str, steer: bool, as_user: bool, model: Option<&str>, prefs: &Preferences, pinned: Option<Route>) -> Outcome {
    let Some(route) = pinned else { return send_automatic(data, target, id, text, steer, as_user, model, prefs); };
    if let Some(reason) = route_problem(target, route, steer) {
        return Outcome::failed(format!("The pinned delivery route {} cannot carry this message. {reason}", route.id()));
    }
    if steer && !super::chain::can_steer(target) {
        return Outcome::failed(format!("The pinned delivery route {} needs a reachable running turn with no pending input.", route.id()));
    }
    match route {
        Route::CodexOwner => codex::steer(&target.id, id, text),
        Route::CodexQueue => codex::send(target, id, text),
        Route::ClaudePlugin => claude::send(data, &target.id, id, text, as_user),
        Route::KimiKap if !prefs.kimi_desktop_delivery => Outcome::failed("Kimi Code Desktop delivery is turned off."),
        Route::KimiKap => kimi::send(&target.id, id, text),
        Route::DeliveryAddon => addons::send(data, target.agent, &target.id, id, text, steer, model),
        Route::CompletionHook => super::stop_mailbox::enqueue(data, target, id, text),
        Route::Acp | Route::AntigravityRpc if target.agent == AgentKind::Antigravity && !prefs.antigravity_delivery => {
            Outcome::failed("Experimental Antigravity delivery is turned off in Agent HUD settings.")
        }
        Route::Acp => acp::send(data, target.agent, &target.id, text),
        Route::AntigravityRpc => antigravity::send(&target.id, text),
        Route::CliNative => cli_native::send(data, target, id, text),
    }
}

pub(super) fn start(host: &super::McpHost, agent: AgentKind, id: &str, folder: &Path, text: &str, model: Option<&str>, effort: Option<&str>) -> Outcome {
    let data = &host.0.directory;
    match agent {
        AgentKind::Codex => codex::start(id, folder, text, model, effort, !folder.starts_with(data.join("session-workspaces"))),
        AgentKind::ClaudeCode => {
            let Some(program) = run_program("claude_code") else {
                return Outcome::failed("Claude Code executable was not found.");
            };
            claude::start(data, &program, folder, text, model, &host.0.claude_starts)
        }
        AgentKind::DeepSeek => addons::start(data, id, folder, text, model, effort),
        AgentKind::Kimi => kimi::start(id, folder, text),
        agent if acp::supports(agent) => acp::start(data, agent, folder, text),
        _ => Outcome::failed("This client cannot start a local session through Agent HUD."),
    }
}

pub(super) fn can_start(data: &Path, client: AgentKind) -> bool {
    match client {
        AgentKind::Codex => start_program("codex").is_some(),
        AgentKind::ClaudeCode => start_program("claude_code").is_some(),
        AgentKind::DeepSeek => addons::can_start(data),
        AgentKind::Kimi => kimi::connected(),
        agent if acp::supports(agent) => acp::can_start(agent),
        _ => false,
    }
}

/// The saved path for one client, read the way the settings page reads it.
pub(super) fn saved(id: &str) -> Option<String> {
    hud_core::clients::saved_program_path(id)
}

/// The program Agent HUD starts a session with; `None` when the client can
/// only be opened.
pub(super) fn start_program(id: &str) -> Option<PathBuf> {
    hud_core::clients::start_program(id, saved(id).as_deref())
}

/// The program a real run takes: the unified answer, with one synchronous
/// re-probe before giving up so a Store-only install that the last background
/// probe had not reached yet still runs.
pub(super) fn run_program(id: &str) -> Option<PathBuf> {
    hud_core::clients::run_program(id, saved(id).as_deref())
}

/// Whether Agent HUD can stop a turn of this client over a verified Windows route.
pub(super) fn stoppable_turn(agent: AgentKind) -> bool {
    agent == AgentKind::DeepSeek || acp::supports(agent)
}

/// Ends the turn `turn` of one session, or the one in progress where named.
pub(super) fn stop_turn(data: &Path, target: &SessionView, id: &str, turn: Option<&str>) -> Outcome {
    if !stoppable_turn(target.agent) {
        return Outcome::failed("Agent HUD has no verified Windows route to stop a turn of this client.");
    }
    if acp::supports(target.agent) {
        acp::stop_turn(target.agent, &target.id)
    } else {
        addons::stop(data, target.agent, &target.id, id, turn)
    }
}

/// What a session row may be stopped at, for the HUD composer.
pub(super) fn stop_control(data: &Path, session: &SessionView) -> Option<Value> {
    if !stoppable_turn(session.agent) { return None; }
    if acp::supports(session.agent) {
        return acp::turn_running(session.agent, &session.id).then(|| json!({"turn": "acp-turn"}));
    }
    addons::turn_of(data, session.agent, &session.id).map(|turn| json!({"turn": turn}))
}

pub(super) fn permission_levels(agent: AgentKind) -> Vec<Value> {
    match agent {
        AgentKind::ClaudeCode | AgentKind::Codex | AgentKind::DeepSeek | AgentKind::Kimi => Vec::new(),
        _ => Vec::new(),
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
        AgentKind::Kimi => true,
        _ => false,
    }
}

fn unified(basename: &str) -> Option<PathBuf> {
    let id = match basename.to_ascii_lowercase().as_str() {
        "claude.exe" => "claude_code",
        "codex.exe" => "codex",
        _ => return None,
    };
    hud_core::clients::installation_cached(id, saved(id).as_deref()).selected.map(PathBuf::from)
}

fn path_executable(basename: &str, fallback: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    if let Some(path) = unified(basename) {
        return Some(path);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).map(|directory| directory.join(basename)).chain(fallback)
        .find(|path| path.is_file())
}

pub(super) fn user_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)
}

#[cfg(test)]
mod tests;
