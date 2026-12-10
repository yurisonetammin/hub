use super::catalog::{catalog, share_group, ClientDef, F_LEGACY, F_PLAN};
use super::discover::{self, HostFacts, Presence};
use super::features::{self, FeatureRow};
use super::installation::{self, Installation};
use super::merge::same_entitlement;
use crate::protocol::{AccountQuotaView, AgentKind, HudConfig, SessionView};
use serde::Serialize;

#[derive(Clone, Debug, Default)]
pub struct LogSummary {
    pub sessions: u32,
    pub missing_tokens: u32,
    pub a2a: u32,
    pub verified: bool,
}

#[derive(Clone, Debug)]
pub struct CardInput<'a> {
    pub config: &'a HudConfig,
    pub accounts: &'a [AccountQuotaView],
    pub sessions: &'a [SessionView],
    pub facts: &'a HostFacts,
    pub logs: &'a std::collections::HashMap<String, LogSummary>,
    pub now_ms: i64,
    pub manus_ready: bool,
    /// Answer from the last probe instead of waiting for the host, so the
    /// cards appear first and the probes finish behind them.
    pub cached: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ClientCard {
    pub id: String,
    pub agent: AgentKind,
    pub label: String,
    pub vendor: String,
    pub legacy: bool,
    pub rank: u16,
    pub presence: String,
    pub evidence: Vec<String>,
    pub enabled: bool,
    pub features: Vec<FeatureRow>,
    pub account_ids: Vec<String>,
    pub merged: bool,
    pub merge_peers: Vec<String>,
    pub quota_role: String,
    pub refresh: String,
    pub launch_path: Option<String>,
    pub unverified: Vec<String>,
    /// The unified program answer: candidates, selection, version, reasons.
    pub install: Installation,
    /// What operations this client supports once installed, separate from
    /// the person's switches and from any session being connected.
    pub capabilities: Vec<installation::Capability>,
    /// Every answered question about this client — `installed`, `open` and
    /// `start` from the program answer, and whatever the host adds about
    /// reaching a session, sending and stopping.
    pub findings: Vec<installation::Finding>,
    /// At least one live session is routed to this client right now.
    pub connected: bool,
}

pub fn build_cards(input: &CardInput<'_>) -> Vec<ClientCard> {
    catalog().into_iter().map(|client| one(&client, input)).collect()
}

fn one(client: &ClientDef, input: &CardInput<'_>) -> ClientCard {
    let presence: Presence = discover::presence_for(client, input.facts, input.sessions);
    let accounts = client_accounts(client, input.accounts);
    let peers = merge_peers(client, input.accounts);
    let merged = !peers.is_empty();
    let sessions = discover::client_sessions(client, input.sessions);
    let stale = discover::stale_live(&sessions, input.now_ms);
    let log = input.logs.get(client.id).cloned().unwrap_or_default();
    let features = features::rows(
        client,
        input.config,
        &presence,
        &accounts,
        stale,
        log.verified,
        input.manus_ready,
    );
    let unverified = features
        .iter()
        .filter(|row| row.state == "unverified")
        .map(|row| row.id.clone())
        .collect();
    let custom = input.config.client_prefs.get(client.id).and_then(|pref| pref.program_path.clone());
    let install = if input.cached {
        installation::install_for_cached(client, custom.as_deref(), input.facts)
    } else {
        installation::install_for(client, custom.as_deref(), input.facts)
    };
    let capabilities = installation::capabilities(client, &install);
    let findings = install.findings.clone();
    let connected = !sessions.is_empty();
    ClientCard {
        id: client.id.to_string(),
        agent: client.agent,
        label: client.label.to_string(),
        vendor: client.vendor.to_string(),
        legacy: client.flags & F_LEGACY != 0,
        rank: client.rank,
        presence: presence.state.to_string(),
        evidence: presence.evidence.into_iter().map(str::to_string).collect(),
        enabled: input.config.client_prefs.get(client.id).map(|pref| pref.enabled).unwrap_or(true),
        features,
        account_ids: accounts.iter().map(|account| account.id.clone()).collect(),
        merged,
        merge_peers: peers,
        quota_role: if client.flags & F_PLAN != 0 { "plan" } else if client.flags & super::catalog::F_QUOTA != 0 { "client" } else { "none" }.into(),
        refresh: if super::refresh::is_running(client.vendor) || installation::probes_running() { "running" } else { "idle" }.into(),
        launch_path: discover::launch_path(client, input.facts),
        unverified,
        install,
        capabilities,
        findings,
        connected,
    }
}

fn client_accounts(client: &ClientDef, accounts: &[AccountQuotaView]) -> Vec<AccountQuotaView> {
    accounts
        .iter()
        .filter(|account| owns_account(client, account))
        .cloned()
        .collect()
}

fn owns_account(client: &ClientDef, account: &AccountQuotaView) -> bool {
    if account.agent != client.agent { return false; }
    if client.agent == crate::AgentKind::ClaudeCode {
        return (client.id == "claude-desktop") == account.id.starts_with("claude-desktop:");
    }
    true
}

fn merge_peers(client: &ClientDef, accounts: &[AccountQuotaView]) -> Vec<String> {
    let Some(group) = share_group(client.id) else {
        return Vec::new();
    };
    catalog()
        .into_iter()
        .filter(|other| other.id != client.id && share_group(other.id) == Some(group))
        .filter(|other| {
            accounts.iter().filter(|account| owns_account(client, account)).any(|left| {
                accounts.iter().filter(|account| owns_account(other, account)).any(|right| same_entitlement(left, right))
            })
        })
        .map(|other| other.id.to_string())
        .collect()
}
