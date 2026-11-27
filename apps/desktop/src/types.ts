export type AgentKind =
  | "codex"
  | "antigravity"
  | "workbuddy"
  | "claude_code"
  | "cursor"
  | "gemini_cli"
  | "opencode"
  | "codebuddy"
  | "codebuddy_cn"
  | "deepseek"
  | "grok_cli"
  | "grok_bot"
  | "copilot"
  | "openclaw"
  | "hermes"
  | "zcode"
  | "qwen"
  | "kimi"
  | "pi"
  | "oh_my_pi"
  | "qoder"
  | "qoder_cn"
  | "qoder_work"
  | "trae"
  | "trae_cn"
  | "devin"
  | "glm"
  | "minimax"
  | "minimax_code"
  | "ark"
  | "kilo"
  | "mimo_code"
  | "teleagent"
  | "droid"
  | "cline"
  | "roo_code"
  | "goose";

export type SessionStatus =
  | "waiting_approval"
  | "waiting_input"
  | "running"
  | "error"
  | "done"
  | "idle";

export type SessionSource = "hook" | "log_watcher" | "process" | "simulated";
export type DockSide = "left" | "right";
export type ThemePreset = "obsidian" | "cyber" | "slate" | "warm";
export type MotionLevel = "full" | "subtle" | "reduced";
export type GlowMode = "hybrid" | "status" | "quota";
export type RailSnapMode = "free" | "thirds";
export type HotkeyAction = "toggle_drawer" | "approve_top" | "deny_top" | "toggle_dock";
export type LanguagePref = "system" | "zh-CN" | "en" | "ja";
export type RiskLevel = "normal" | "high";
export type RuleScope = "session" | "global";
export type NotifyKind = "approval_requested" | "session_done" | "session_error";

export type ApprovalOutcome =
  | "allowed_once"
  | "always_allowed"
  | "auto_allowed_rule"
  | "denied"
  | "timed_out_fallback"
  | "manual_fallback";

export type QuotaStatus =
  | "ok"
  | "unavailable"
  | "auth_required"
  | "rate_limited"
  | "error";

export interface QuotaWindow {
  label: string;
  used_pct: number | null;
  remaining_pct: number | null;
  used: number | null;
  limit: number | null;
  unit: string | null;
  resets_at_ms: number | null;
}

export interface AccountQuotaView {
  id: string;
  agent: AgentKind;
  provider: string;
  account_label: string | null;
  plan: string | null;
  status: QuotaStatus;
  windows: QuotaWindow[];
  balance: number | null;
  balance_currency: string | null;
  note: string | null;
  updated_at_ms: number;
}

export interface HotkeyBindingStatus {
  action: HotkeyAction;
  shortcut: string;
  registered: boolean;
  error: string | null;
}

export interface HudConfig {
  dock_side: DockSide;
  rail_y_ratio: number;
  dnd: boolean;
  approval_timeout_secs: number;
  drawer_pinned: boolean;
  sound_enabled: boolean;
  toast_enabled: boolean;
  auto_approve_safe: boolean;
  global_allow_tools: string[];
  monitor_index: number;
  hide_on_fullscreen: boolean;
  daily_budget_usd: number;
  wsl_bridge_enabled: boolean;
  wsl_bridge_port: number;
  wsl_scan_enabled: boolean;
  theme: ThemePreset;
  surface_opacity: number;
  motion_level: MotionLevel;
  glow_mode: GlowMode;
  glow_warn_pct: number;
  glow_danger_pct: number;
  rail_auto_hide: boolean;
  rail_snap_mode: RailSnapMode;
  hotkeys_enabled: boolean;
  hotkey_toggle_drawer: string;
  hotkey_approve_top: string;
  hotkey_deny_top: string;
  hotkey_toggle_dock: string;
  language: LanguagePref;
}

export interface SessionView {
  id: string;
  agent: AgentKind;
  title: string;
  cwd: string | null;
  pid: number | null;
  status: SessionStatus;
  activity: string;
  source: SessionSource;
  started_at_ms: number;
  updated_at_ms: number;
  pending_approval_count: number;
  parent_session_id?: string | null;
  subagent_count?: number;
  client_surface?: string | null;
  model?: string | null;
  context_window?: number | null;
  compacted?: boolean;
  rate_limited?: boolean;
  active_tools?: string[];
  last_duration_ms?: number | null;
}

export interface ApprovalRequest {
  id: string;
  session_id: string;
  agent: AgentKind;
  cwd: string | null;
  tool_name: string;
  summary: string;
  raw_args: unknown;
  risk_level: RiskLevel;
  risk_reason: string | null;
  created_at_ms: number;
  expires_at_ms: number;
}

export type ApprovalDecision =
  | { kind: "allow_once" }
  | { kind: "always_allow_session" }
  | { kind: "deny"; reason?: string | null }
  | { kind: "fallback" };

export interface ApprovalHistoryEntry {
  id: string;
  session_id: string;
  agent: AgentKind;
  tool_name: string;
  summary: string;
  outcome: ApprovalOutcome;
  reason: string | null;
  risk_level: RiskLevel;
  decided_at_ms: number;
}

export interface AllowRuleView {
  scope: RuleScope;
  session_id: string | null;
  tool_name: string;
}

export interface HudNotificationEvent {
  kind: NotifyKind;
  agent: AgentKind;
  title: string;
  body: string;
  high_risk: boolean;
}

export interface DailyUsageBucket {
  date: string;
  total_tokens: number;
  input_tokens: number;
  output_tokens: number;
  cache_tokens: number;
  cost_usd: number;
}

export interface UsageBreakdownItem {
  key: string;
  total_tokens: number;
  cost_usd: number;
  events_count: number;
}

export interface UsageSummary {
  today_tokens: number;
  today_cost_usd: number;
  last_5h_tokens: number;
  last_5h_cost_usd: number;
  last_30d_tokens: number;
  last_30d_cost_usd: number;
  daily_budget_usd: number;
  budget_ratio: number;
  daily: DailyUsageBucket[];
  by_agent: UsageBreakdownItem[];
  by_model: UsageBreakdownItem[];
  by_project: UsageBreakdownItem[];
}

export interface MonitorInfoView {
  index: number;
  name: string;
  is_primary: boolean;
  left: number;
  top: number;
  right: number;
  bottom: number;
  dpi_scale: number;
}

export interface HudSnapshot {
  sessions: SessionView[];
  approvals: ApprovalRequest[];
  config: HudConfig;
  hook_exe_path: string | null;
  pipe_name: string;
  history: ApprovalHistoryEntry[];
  rules: AllowRuleView[];
  usage: UsageSummary;
  accounts: AccountQuotaView[];
  http_bridge_url: string | null;
  http_bridge_token: string | null;
  rail_collapsed: boolean;
  hotkeys: HotkeyBindingStatus[];
}

export interface HookConfigStatus {
  agent: AgentKind;
  config_path: string;
  installed: boolean;
  file_exists: boolean;
  stale_path: boolean;
  preview_json: string;
  note: string | null;
}

export interface HealthDiagnostics {
  pipe_name: string;
  pipe_alive: boolean;
  pipe_latency_ms: number | null;
  hook_exe_path: string | null;
  hook_exe_exists: boolean;
  http_bridge_alive: boolean;
  http_bridge_url: string | null;
  wsl_distros: string[];
  agents: HookConfigStatus[];
  webview_recoveries: number;
  autostart_enabled: boolean;
  app_version: string;
}

export interface E2eHookTestResult {
  agent: AgentKind;
  exit_code: number;
  stdout: string;
  stderr: string;
  elapsed_ms: number;
  passed: boolean;
}
