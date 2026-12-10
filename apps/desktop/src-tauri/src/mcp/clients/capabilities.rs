use super::{acp, addons, antigravity, claude, cli_native, codex, kimi, pinned_route, route_problem, Path, Preferences, Route};
use hud_core::clients::{Finding, ITEM_REACHABLE, ITEM_SEND, ITEM_STOP};
use hud_core::{AgentKind, SessionView};

/// The delivery route Agent HUD has for a client, if any: what "send" is
/// answered from, apart from whether a session happens to be connected.
pub(in crate::mcp) fn route(agent: AgentKind) -> Option<&'static str> {
    match agent {
        AgentKind::Codex => Some("codex-rpc"),
        AgentKind::ClaudeCode => Some("claude-plugin"),
        AgentKind::Kimi => Some("kimi-kap"),
        client if addons::CLIENTS.contains(&client) => Some("delivery-addon"),
        client if acp::supports(client) => Some("acp"),
        client if cli_native::supports(client) => Some("cli-native"),
        _ => None,
    }
}

/// Whether Agent HUD can stop a turn of this client.
pub(in crate::mcp) fn stoppable(agent: AgentKind) -> bool {
    hud_platform_win::stop_delivery::stop_limit(agent).is_some()
}

/// The session-side answers for one session: reaching it, sending to this
/// client and stopping a turn of it. Three questions, three pieces of
/// evidence; none of them is folded into another.
pub(in crate::mcp) fn session_findings(session: &SessionView, reachable: Option<bool>, reason: Option<&'static str>, prefs: &Preferences) -> Vec<Finding> {
    let reach = Finding::from_answer(ITEM_REACHABLE, reachable, reason, vec![format!("session: {}", session.id)]);
    let card = hud_core::clients::client_id(session.agent, session.client_surface.as_deref());
    vec![reach, send_finding(session.agent, prefs.route_for(card), card), stop_finding(session.agent)]
}

/// The session-side answers for one client, from its live sessions.
pub(in crate::mcp) fn client_findings(data: &Path, client: &hud_core::clients::ClientDef, sessions: &[SessionView], enabled: bool, prefs: &Preferences) -> Vec<Finding> {
    let mine: Vec<&SessionView> = sessions.iter().filter(|session| {
        hud_core::clients::client_id(session.agent, session.client_surface.as_deref()) == client.id
    }).collect();
    let probe = |session: &SessionView| reachability(data, session, enabled, prefs);
    let answered = mine.iter().map(|session| probe(session))
        .find(|(ok, _)| *ok == Some(true))
        .or_else(|| mine.first().map(|session| probe(session)));
    let (reachable, reason) = answered.unwrap_or((None, Some("no_session")));
    let mut evidence = vec![format!("sessions of this client: {}", mine.len())];
    if let Some(session) = mine.first() {
        evidence.push(format!("session: {}", session.id));
    }
    vec![Finding::from_answer(ITEM_REACHABLE, reachable, reason, evidence), send_finding(client.agent, prefs.route_for(client.id), client.id), stop_finding(client.agent)]
}

fn send_finding(agent: AgentKind, pinned: Option<Route>, card: &str) -> Finding {
    if let Some(route) = pinned {
        let evidence = vec![format!("pinned route: {}", route.id())];
        return if hud_core::clients::by_id(card).is_some_and(|client| route.delivers(&client)) {
            Finding::yes(ITEM_SEND, evidence)
        } else {
            Finding::no(ITEM_SEND, "pinned_route_cannot_queue", evidence)
        };
    }
    match route(agent) {
        Some(route) => Finding::yes(ITEM_SEND, vec![format!("route: {route}")]),
        None => Finding::no(ITEM_SEND, "no_message_channel", vec!["no native Windows delivery route is registered".into()]),
    }
}

fn stop_finding(agent: AgentKind) -> Finding {
    if stoppable(agent) {
        Finding::yes(ITEM_STOP, vec!["a stop route is registered for this client".into()])
    } else {
        Finding::no(ITEM_STOP, "unsupported", vec!["no stop route is registered for this client".into()])
    }
}

pub(in crate::mcp) fn reachability(data: &Path, session: &SessionView, messages_on: bool, prefs: &Preferences) -> (Option<bool>, Option<&'static str>) {
    if !messages_on {
        return (Some(false), Some("Messages to this client are turned off."));
    }
    if let Some(route) = pinned_route(session, prefs) {
        if let Some(reason) = route_problem(session, route, false) {
            return (Some(false), Some(reason));
        }
    }
    match session.agent {
        AgentKind::Codex if uuid::Uuid::parse_str(&session.id).is_err() => (Some(false), Some("Waiting for a Codex thread id.")),
        AgentKind::Codex if codex::executable().is_none() => (Some(false), Some("Codex CLI was not found.")),
        AgentKind::Codex if !codex::thread_open_for(session) && !codex::desktop_installed() => (None, Some("The Codex thread is not open and Codex Desktop is not installed.")),
        AgentKind::Codex => (Some(true), None),
        AgentKind::ClaudeCode if claude::checked_in(data, &session.id) => (Some(true), None),
        AgentKind::ClaudeCode => (Some(false), Some("This session has not checked in with the Agent HUD Claude Code plugin.")),
        AgentKind::Antigravity if !prefs.antigravity_delivery => (Some(false), Some("Enable experimental Antigravity delivery in Agent HUD settings.")),
        AgentKind::Antigravity if acp::owns(data, AgentKind::Antigravity, &session.id) => (Some(true), None),
        AgentKind::Antigravity if antigravity::running() && uuid::Uuid::parse_str(session.id.strip_prefix("antigravity:").unwrap_or(&session.id)).is_ok() => (Some(true), None),
        AgentKind::Antigravity => (Some(false), Some("Open an Antigravity IDE/Desktop conversation or start an Antigravity CLI ACP session.")),
        AgentKind::Kimi if prefs.kimi_desktop_delivery && session.id.starts_with("kimi:kap:") => (Some(true), None),
        AgentKind::Kimi if kimi::desktop(session) => (Some(false), Some("Enable Kimi Code Desktop delivery and open its local server.")),
        client if addons::CLIENTS.contains(&client) => {
            if addons::reachable(data, client, &session.id) {
                (Some(true), None)
            } else if cli_native::eligible(session) {
                (Some(true), Some("Messages dispatch via CLI native resume when idle."))
            } else {
                (Some(false), Some("The session has not checked in with its Agent HUD delivery add-on."))
            }
        }
        client if acp::owns(data, client, &session.id) => (Some(true), None),
        _ if super::super::stop_mailbox::eligible(session) => (Some(true), Some("Messages enter on the session's next completion.")),
        _ if cli_native::eligible(session) => (Some(true), Some("Messages dispatch via CLI gateway or resume.")),
        _ if super::super::stop_mailbox::supports(session) => (Some(false), Some("The Windows completion hook has not reported this session.")),
        _ => (Some(false), Some("No native Windows delivery route is registered for this client.")),
    }
}
