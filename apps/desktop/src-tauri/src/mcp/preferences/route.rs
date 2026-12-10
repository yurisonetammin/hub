//! Delivery routes a client card may offer or pin.
use hud_core::clients::ClientDef;
use hud_core::AgentKind;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Route {
    /// Codex CLI's own RPC server queues the prompt into the thread.
    CodexQueue,
    /// Codex Desktop's owner channel steers the running turn.
    CodexOwner,
    /// Agent HUD's Claude Code plugin.
    ClaudePlugin,
    /// Kimi Code Desktop's local server.
    KimiKap,
    /// The delivery add-on a DeepSeek, Pi, Oh My Pi, Step Code, OpenCode-family, or VS Code Bridge session checks in with.
    DeliveryAddon,
    /// Agent HUD's Windows completion hook mailbox.
    CompletionHook,
    /// Agent Client Protocol (`acp`) managed stdio server route.
    Acp,
    /// Antigravity local language server RPC (`SendUserCascadeMessage`).
    AntigravityRpc,
    /// Native CLI gateway / session-message / resume delivery route.
    CliNative,
}

impl Route {
    pub fn id(self) -> &'static str {
        match self {
            Self::CodexQueue => "codex-queue",
            Self::CodexOwner => "codex-owner",
            Self::ClaudePlugin => "claude-plugin",
            Self::KimiKap => "kimi-kap",
            Self::DeliveryAddon => "delivery-addon",
            Self::CompletionHook => "completion-hook",
            Self::Acp => "acp",
            Self::AntigravityRpc => "antigravity-rpc",
            Self::CliNative => "cli-native",
        }
    }

    /// The routes registered for one client card, first choice first.
    pub fn of(client: &ClientDef) -> Vec<Self> {
        let hook = super::super::clients::stoppable(client.agent).then_some(Self::CompletionHook);
        let acp = super::super::clients::acp::supports(client.agent).then_some(Self::Acp);
        let native = super::super::clients::cli_native::supports(client.agent).then_some(Self::CliNative);
        if client.agent == AgentKind::Antigravity {
            return vec![Self::Acp, Self::AntigravityRpc];
        }
        let mut out: Vec<Self> = match super::super::clients::route(client.agent) {
            Some("codex-rpc") => vec![Self::CodexQueue, Self::CodexOwner],
            Some("claude-plugin") => vec![Self::ClaudePlugin],
            Some("kimi-kap") => [Some(Self::KimiKap), hook].into_iter().flatten().collect(),
            Some("delivery-addon") => [Some(Self::DeliveryAddon), native].into_iter().flatten().collect(),
            _ => [acp, native, hook].into_iter().flatten().collect(),
        };
        if out.is_empty() {
            out.extend(hook);
        }
        out
    }

    pub fn reaches(self, client: &ClientDef) -> Result<(), &'static str> {
        use Route::*;
        let codex = client.agent == AgentKind::Codex;
        let claude = client.agent == AgentKind::ClaudeCode;
        let kimi = client.agent == AgentKind::Kimi;
        let agy = client.agent == AgentKind::Antigravity;
        let desktop = client.surface == "desktop";
        let cli = client.surface == "cli";
        match self {
            CodexQueue if codex => Ok(()),
            CodexOwner if codex && desktop => Ok(()),
            CodexOwner if codex => Err("owner_desktop_only"),
            ClaudePlugin if claude && !desktop => Ok(()),
            ClaudePlugin if claude => Err("plugin_cli_only"),
            KimiKap if kimi && desktop => Ok(()),
            KimiKap if kimi => Err("kap_desktop_only"),
            DeliveryAddon if super::super::clients::addons::CLIENTS.contains(&client.agent) => Ok(()),
            CompletionHook if kimi && desktop => Err("hook_needs_check_in"),
            CompletionHook if super::super::clients::stoppable(client.agent) => Ok(()),
            Acp if agy && cli => Ok(()),
            Acp if agy => Err("acp_cli_only"),
            Acp if super::super::clients::acp::supports(client.agent) => Ok(()),
            AntigravityRpc if agy && !cli => Ok(()),
            AntigravityRpc if agy => Err("rpc_desktop_only"),
            CliNative if super::super::clients::cli_native::supports(client.agent) => Ok(()),
            _ => Err("not_this_agent"),
        }
    }

    pub fn steers(self, client: &ClientDef) -> bool {
        match self {
            Self::CodexOwner => client.agent == AgentKind::Codex,
            Self::DeliveryAddon => client.agent == AgentKind::DeepSeek,
            _ => false,
        }
    }

    pub fn delivers(self, client: &ClientDef) -> bool {
        self != Self::CodexOwner && self.reaches(client).is_ok()
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteOption {
    pub route: Route,
    pub reaches: bool,
    pub reason: Option<&'static str>,
    pub delivers: bool,
    pub steers: bool,
}
