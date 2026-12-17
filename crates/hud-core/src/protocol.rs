use crate::agents::registry;
pub use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow, ResetCreditItem, ResetCredits};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

mod interactions;
pub use interactions::*;
mod active_agent;
pub use active_agent::ActiveAgentView;
mod usage_analytics;
pub use usage_analytics::*;
mod price_views;
pub use price_views::*;

pub const DEFAULT_PIPE_NAME: &str = r"\\.\pipe\agent-hud-v1";
pub const DEFAULT_APPROVAL_TIMEOUT_SECS: u64 = 60;
pub const DEFAULT_WSL_BRIDGE_PORT: u16 = 47831;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    Codex, Antigravity,
    #[serde(rename = "workbuddy")] WorkBuddy,
    ClaudeCode, Cursor, GeminiCli,
    #[serde(rename = "opencode")] OpenCode,
    #[serde(rename = "codebuddy")] CodeBuddy,
    #[serde(rename = "codebuddy_cn")] CodeBuddyCn,
    #[serde(rename = "deepseek")] DeepSeek,
    GrokCli, GrokBot, Copilot,
    #[serde(rename = "openclaw")] OpenClaw,
    Hermes,
    #[serde(rename = "zcode")] ZCode,
    Qwen, Kimi, Pi, OhMyPi, Qoder, QoderCn, QoderWork, Trae, TraeCn, Devin, Glm,
    #[serde(rename = "minimax")] MiniMax,
    #[serde(rename = "minimax_code")] MiniMaxCode,
    Ark, Kilo, MimoCode,
    #[serde(rename = "teleagent")] TeleAgent,
    Droid, Cline, RooCode, Goose,
    #[serde(rename = "kimi_work")] KimiWork,
    #[serde(rename = "qwen_work")] QwenWork,
    #[serde(rename = "command_code")] CommandCode,
    #[serde(rename = "prime_agent")] PrimeAgent,
    #[serde(rename = "muse_code")] MuseCode,
    Manus,
    #[serde(rename = "step_code")] StepCode,
    Perplexity,
    #[serde(rename = "gemini_desktop")] GeminiDesktop,
    #[serde(rename = "qwen_desktop")] QwenDesktop,
    #[serde(rename = "doubao_desktop")] DoubaoDesktop,
}

impl AgentKind {
    pub fn label(&self) -> &'static str { registry::descriptor(*self).label }
    pub fn cli_arg(&self) -> &'static str { registry::descriptor(*self).id }
    pub fn family(&self) -> &'static str { registry::descriptor(*self).family }
    pub fn all() -> &'static [AgentKind] { &registry::ALL_KINDS }
}

impl fmt::Display for AgentKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.cli_arg())
    }
}

impl FromStr for AgentKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        registry::parse_kind(s).ok_or_else(|| format!("Unknown agent kind: {s}"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    WaitingApproval,
    WaitingInput,
    Running,
    Error,
    Done,
    Idle,
}

impl SessionStatus {
    pub fn priority_rank(&self) -> u8 {
        match self {
            SessionStatus::WaitingApproval => 0,
            SessionStatus::WaitingInput => 1,
            SessionStatus::Running => 2,
            SessionStatus::Error => 3,
            SessionStatus::Done => 4,
            SessionStatus::Idle => 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionSource {
    Hook,
    LogWatcher,
    Process,
    Simulated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockSide {
    Left,
    #[default]
    Right,
    Top,
    Bottom,
}

impl DockSide {
    /// Whether the rail strip lies along a vertical screen edge, laid out as
    /// a vertical capsule column; top/bottom edges lay it out as a row.
    pub fn vertical_rail(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    /// The next side the dock-flip control cycles through.
    pub fn next(self) -> Self {
        match self {
            Self::Right => Self::Left,
            Self::Left => Self::Bottom,
            Self::Bottom => Self::Top,
            Self::Top => Self::Right,
        }
    }
}

mod visuals;
pub use visuals::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyAction {
    ToggleDrawer,
    ApproveTop,
    DenyTop,
    ToggleDock,
    CaptureClipboard,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotkeyBindingStatus {
    pub action: HotkeyAction,
    pub shortcut: String,
    pub registered: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RiskLevel {
    #[default]
    Normal,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalOutcome {
    AllowedOnce,
    AlwaysAllowed,
    AutoAllowedRule,
    Denied,
    TimedOutFallback,
    ManualFallback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleScope {
    Session,
    Global,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotifyKind {
    ApprovalRequested,
    SessionDone,
    SessionError,
    QuotaEarlyReset,
}

mod config;
mod ipc;
mod screens;
pub use config::{ClientPreference, HudConfig};
pub use ipc::{IpcRequest, IpcResponse};
pub use screens::{hud_screen_window_label, MonitorInfoView, ScreenHudView, ScreenLayoutOverride};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionView {
    pub id: String,
    pub agent: AgentKind,
    pub title: String,
    pub cwd: Option<String>,
    pub pid: Option<u32>,
    pub status: SessionStatus,
    pub activity: String,
    pub source: SessionSource,
    pub started_at_ms: i64,
    pub updated_at_ms: i64,
    pub pending_approval_count: usize,
    #[serde(default)]
    pub parent_session_id: Option<String>,
    #[serde(default)]
    pub subagent_count: usize,
    #[serde(default)]
    pub client_surface: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub compacted: bool,
    #[serde(default)]
    pub rate_limited: bool,
    #[serde(default)]
    pub active_tools: Vec<String>,
    #[serde(default)]
    pub last_duration_ms: Option<u64>,
    #[serde(default)]
    pub reply_preview: Option<ReplyPreview>,
}

impl SessionView {
    pub fn new_base(
        id: String, agent: AgentKind, title: String, cwd: Option<String>, pid: Option<u32>,
        status: SessionStatus, activity: String, source: SessionSource, now_ms: i64,
    ) -> Self {
        Self {
            id, agent, title, cwd, pid, status, activity, source,
            started_at_ms: now_ms, updated_at_ms: now_ms, pending_approval_count: 0,
            parent_session_id: None, subagent_count: 0, client_surface: None, model: None,
            context_window: None, compacted: false, rate_limited: false,
            active_tools: Vec::new(), last_duration_ms: None,
            reply_preview: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HudSnapshot {
    /// UTC build time of this snapshot; excluded from fact-change comparisons
    /// (quiet rounds publish only a clock heartbeat instead of the full snapshot).
    #[serde(default)]
    pub generated_at_ms: i64,
    pub sessions: Vec<SessionView>,
    pub approvals: Vec<ApprovalRequest>,
    #[serde(default)]
    pub native_receipts: Vec<NativeReceipt>,
    pub config: HudConfig,
    pub hook_exe_path: Option<String>,
    pub pipe_name: String,
    pub history: Vec<ApprovalHistoryEntry>,
    pub rules: Vec<AllowRuleView>,
    pub usage: UsageSummary,
    #[serde(default)]
    pub accounts: Vec<AccountQuotaView>,
    /// Products with a confirmed interactive instance. Empty is a real result.
    #[serde(default)]
    pub active_agents: Vec<ActiveAgentView>,
    #[serde(default)]
    pub account_analytics: crate::account_monitor::AccountAnalytics,
    pub http_bridge_url: Option<String>,
    pub http_bridge_token: Option<String>,
    pub rail_collapsed: bool,
    /// Per-display HUD state (identity, layout, rail runtime flags).
    #[serde(default)]
    pub screens: Vec<ScreenHudView>,
    pub hotkeys: Vec<HotkeyBindingStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HudNotificationEvent {
    pub kind: NotifyKind,
    pub agent: AgentKind,
    pub title: String,
    pub body: String,
    pub high_risk: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookConfigStatus {
    pub agent: AgentKind,
    pub config_path: String,
    pub installed: bool,
    pub file_exists: bool,
    pub stale_path: bool,
    pub preview_json: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthDiagnostics {
    pub pipe_name: String,
    pub pipe_alive: bool,
    pub pipe_latency_ms: Option<u64>,
    pub hook_exe_path: Option<String>,
    pub hook_exe_exists: bool,
    pub http_bridge_alive: bool,
    pub http_bridge_url: Option<String>,
    pub wsl_distros: Vec<String>,
    pub agents: Vec<HookConfigStatus>,
    #[serde(default)]
    pub webview_recoveries: u64,
    #[serde(default)]
    pub autostart_enabled: bool,
    #[serde(default)]
    pub app_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct E2eHookTestResult {
    pub agent: AgentKind,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub elapsed_ms: u64,
    pub passed: bool,
}
