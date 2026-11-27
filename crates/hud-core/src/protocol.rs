use crate::agents::registry;
pub use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreset {
    #[default]
    Obsidian,
    Cyber,
    Slate,
    Warm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MotionLevel {
    #[default]
    Full,
    Subtle,
    Reduced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GlowMode {
    #[default]
    Hybrid,
    Status,
    Quota,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RailSnapMode {
    #[default]
    Free,
    Thirds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyAction {
    ToggleDrawer,
    ApproveTop,
    DenyTop,
    ToggleDock,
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
}

fn default_true() -> bool { true }
fn default_rail_y_ratio() -> f64 { 0.42 }
fn default_timeout_secs() -> u64 { DEFAULT_APPROVAL_TIMEOUT_SECS }
fn default_daily_budget_usd() -> f64 { 10.0 }
fn default_wsl_bridge_port() -> u16 { DEFAULT_WSL_BRIDGE_PORT }
fn default_surface_opacity() -> f64 { 0.92 }
fn default_glow_warn_pct() -> u8 { 70 }
fn default_glow_danger_pct() -> u8 { 90 }
fn default_hotkey_toggle_drawer() -> String { "Alt+Shift+H".to_string() }
fn default_hotkey_approve_top() -> String { "Alt+Shift+Y".to_string() }
fn default_hotkey_deny_top() -> String { "Alt+Shift+N".to_string() }
fn default_hotkey_toggle_dock() -> String { "Alt+Shift+S".to_string() }
fn default_language() -> String { "system".to_string() }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HudConfig {
    #[serde(default)]
    pub dock_side: DockSide,
    #[serde(default = "default_rail_y_ratio")]
    pub rail_y_ratio: f64,
    #[serde(default)]
    pub dnd: bool,
    #[serde(default = "default_timeout_secs")]
    pub approval_timeout_secs: u64,
    #[serde(default)]
    pub drawer_pinned: bool,
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
    #[serde(default = "default_true")]
    pub toast_enabled: bool,
    #[serde(default)]
    pub auto_approve_safe: bool,
    #[serde(default)]
    pub global_allow_tools: Vec<String>,
    #[serde(default)]
    pub monitor_index: usize,
    #[serde(default = "default_true")]
    pub hide_on_fullscreen: bool,
    #[serde(default = "default_daily_budget_usd")]
    pub daily_budget_usd: f64,
    #[serde(default = "default_true")]
    pub wsl_bridge_enabled: bool,
    #[serde(default = "default_wsl_bridge_port")]
    pub wsl_bridge_port: u16,
    #[serde(default)]
    pub wsl_scan_enabled: bool,
    #[serde(default)]
    pub theme: ThemePreset,
    #[serde(default = "default_surface_opacity")]
    pub surface_opacity: f64,
    #[serde(default)]
    pub motion_level: MotionLevel,
    #[serde(default)]
    pub glow_mode: GlowMode,
    #[serde(default = "default_glow_warn_pct")]
    pub glow_warn_pct: u8,
    #[serde(default = "default_glow_danger_pct")]
    pub glow_danger_pct: u8,
    #[serde(default)]
    pub rail_auto_hide: bool,
    #[serde(default)]
    pub rail_snap_mode: RailSnapMode,
    #[serde(default = "default_true")]
    pub hotkeys_enabled: bool,
    #[serde(default = "default_hotkey_toggle_drawer")]
    pub hotkey_toggle_drawer: String,
    #[serde(default = "default_hotkey_approve_top")]
    pub hotkey_approve_top: String,
    #[serde(default = "default_hotkey_deny_top")]
    pub hotkey_deny_top: String,
    #[serde(default = "default_hotkey_toggle_dock")]
    pub hotkey_toggle_dock: String,
    #[serde(default = "default_language")]
    pub language: String,
}

impl Default for HudConfig {
    fn default() -> Self {
        Self {
            dock_side: DockSide::Right,
            rail_y_ratio: 0.42,
            dnd: false,
            approval_timeout_secs: DEFAULT_APPROVAL_TIMEOUT_SECS,
            drawer_pinned: false,
            sound_enabled: true,
            toast_enabled: true,
            auto_approve_safe: false,
            global_allow_tools: Vec::new(),
            monitor_index: 0,
            hide_on_fullscreen: true,
            daily_budget_usd: 10.0,
            wsl_bridge_enabled: true,
            wsl_bridge_port: DEFAULT_WSL_BRIDGE_PORT,
            wsl_scan_enabled: false,
            theme: ThemePreset::Obsidian,
            surface_opacity: 0.92,
            motion_level: MotionLevel::Full,
            glow_mode: GlowMode::Hybrid,
            glow_warn_pct: 70,
            glow_danger_pct: 90,
            rail_auto_hide: false,
            rail_snap_mode: RailSnapMode::Free,
            hotkeys_enabled: true,
            hotkey_toggle_drawer: default_hotkey_toggle_drawer(),
            hotkey_approve_top: default_hotkey_approve_top(),
            hotkey_deny_top: default_hotkey_deny_top(),
            hotkey_toggle_dock: default_hotkey_toggle_dock(),
            language: default_language(),
        }
    }
}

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
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub id: String,
    pub session_id: String,
    pub agent: AgentKind,
    pub cwd: Option<String>,
    pub tool_name: String,
    pub summary: String,
    pub raw_args: serde_json::Value,
    pub risk_level: RiskLevel,
    pub risk_reason: Option<String>,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApprovalDecision {
    AllowOnce,
    AlwaysAllowSession,
    Deny { reason: Option<String> },
    Fallback,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalHistoryEntry {
    pub id: String,
    pub session_id: String,
    pub agent: AgentKind,
    pub tool_name: String,
    pub summary: String,
    pub outcome: ApprovalOutcome,
    pub reason: Option<String>,
    pub risk_level: RiskLevel,
    pub decided_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AllowRuleView {
    pub scope: RuleScope,
    pub session_id: Option<String>,
    pub tool_name: String,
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
pub struct UsageRecord {
    pub id: String,
    pub event_key: String,
    pub timestamp_ms: i64,
    pub date: String,
    pub agent: AgentKind,
    pub session_id: String,
    pub project: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default)]
    pub reasoning_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub cost_usd: f64,
    #[serde(default)]
    pub model_provider: Option<String>,
    #[serde(default)]
    pub is_local_free: bool,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub compacted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyUsageBucket {
    pub date: String,
    pub total_tokens: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageBreakdownItem {
    pub key: String,
    pub total_tokens: u64,
    pub cost_usd: f64,
    pub events_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UsageSummary {
    pub today_tokens: u64,
    pub today_cost_usd: f64,
    pub last_5h_tokens: u64,
    pub last_5h_cost_usd: f64,
    pub last_30d_tokens: u64,
    pub last_30d_cost_usd: f64,
    pub daily_budget_usd: f64,
    pub budget_ratio: f64,
    pub daily: Vec<DailyUsageBucket>,
    pub by_agent: Vec<UsageBreakdownItem>,
    pub by_model: Vec<UsageBreakdownItem>,
    pub by_project: Vec<UsageBreakdownItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfoView {
    pub index: usize,
    pub name: String,
    pub is_primary: bool,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub dpi_scale: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcRequest {
    LifecycleEvent {
        agent: AgentKind,
        session_id: String,
        event_name: String,
        cwd: Option<String>,
        pid: Option<u32>,
        title_hint: Option<String>,
        tool_name: Option<String>,
        summary: Option<String>,
        status_hint: Option<SessionStatus>,
        source: Option<SessionSource>,
    },
    RequestApproval {
        agent: AgentKind,
        session_id: String,
        cwd: Option<String>,
        pid: Option<u32>,
        title_hint: Option<String>,
        tool_name: String,
        summary: String,
        raw_args: serde_json::Value,
        timeout_secs: Option<u64>,
    },
    Ping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcResponse {
    Ack,
    ApprovalResult { decision: ApprovalDecision },
    Pong { version: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HudSnapshot {
    pub sessions: Vec<SessionView>,
    pub approvals: Vec<ApprovalRequest>,
    pub config: HudConfig,
    pub hook_exe_path: Option<String>,
    pub pipe_name: String,
    pub history: Vec<ApprovalHistoryEntry>,
    pub rules: Vec<AllowRuleView>,
    pub usage: UsageSummary,
    #[serde(default)]
    pub accounts: Vec<AccountQuotaView>,
    pub http_bridge_url: Option<String>,
    pub http_bridge_token: Option<String>,
    pub rail_collapsed: bool,
    pub hotkeys: Vec<HotkeyBindingStatus>,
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
