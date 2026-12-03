import type { AllowRuleView, ApprovalHistoryEntry, ApprovalRequest, NativeReceipt, ReplyPreview } from "./interactionTypes";
export type {
  AllowRuleView, ApprovalAnswer, ApprovalDecision, ApprovalHistoryEntry,
  ApprovalInteraction, ApprovalOutcome, ApprovalQuestion, ApprovalRequest,
  NativeReceipt, ReplyPreview,
} from "./interactionTypes";
import type { CustomPrice, PriceRegion, ResetCredits, UsageSummary, WindowOutlook } from "./ledgerTypes";
export type {
  ActivityStreak, AgentUsageDetail, CustomPrice, DailyUsageBucket, HeatmapDay,
  HeatmapResponse, LedgerRange, ModelUsageStat, PriceCurrency, PriceListEntry,
  PriceListResponse, PriceOrigin, PriceRegion, RelayPriceInfo, ResetCreditItem,
  ResetCredits, SessionUsageDetail, SessionUsageRef, StatisticsBucket,
  StatisticsPrevious, StatisticsQuery, StatisticsResponse, StatisticsTotals,
  TokenBreakdown, TurnCall, TurnInfo, UsageBreakdownItem, UsageSummary,
  WindowBudget, WindowBudgetStatus, WindowConsumed, WindowOutlook,
  WindowReplyRate, WindowSampling,
} from "./ledgerTypes";

export type AgentKind =
  | "codex" | "antigravity" | "workbuddy" | "claude_code" | "cursor"
  | "gemini_cli" | "opencode" | "codebuddy" | "codebuddy_cn" | "deepseek"
  | "grok_cli" | "grok_bot" | "copilot" | "openclaw" | "hermes"
  | "zcode" | "qwen" | "kimi" | "pi" | "oh_my_pi"
  | "qoder" | "qoder_cn" | "qoder_work" | "trae" | "trae_cn"
  | "devin" | "glm" | "minimax" | "minimax_code" | "ark"
  | "kilo" | "mimo_code" | "teleagent" | "droid" | "cline"
  | "roo_code" | "goose"
  | "kimi_work" | "qwen_work" | "command_code" | "prime_agent" | "muse_code"
  | "manus" | "step_code" | "perplexity" | "gemini_desktop" | "qwen_desktop"
  | "doubao_desktop";

export type SessionStatus =
  | "waiting_approval" | "waiting_input" | "running" | "error" | "done" | "idle";

export type SessionSource = "hook" | "log_watcher" | "process" | "simulated";
export type DockSide = "left" | "right" | "top" | "bottom";
export type HudMode = "simple" | "notch";
export type AppearanceMode = "system" | "dark" | "light";
export type GlowStyle = "blur" | "dots" | "ascii" | "blocks" | "braille" | "binary";
export type GlowEffect = "breathe" | "flow" | "scan" | "ripple" | "shimmer" | "boot";
export type ThemePreset = "obsidian" | "cyber" | "slate" | "warm";
export type MotionLevel = "full" | "subtle" | "reduced";
export type GlowMode = "hybrid" | "status" | "quota";
export type RailSnapMode = "free" | "thirds";
export type UsageStyle = "rings" | "segments" | "bars" | "numbers";
export type PanelDensity = "comfortable" | "normal" | "compact";
export type QuotaDisplay = "used" | "remaining";
export type PanelSectionId = "blocks" | "tokens" | "sessions" | "quotaHistory" | "planValue";
export type HotkeyAction = "toggle_drawer" | "approve_top" | "deny_top" | "toggle_dock" | "capture_clipboard";
export type LanguagePref = "system" | "zh-CN" | "en" | "ja";
export type RiskLevel = "normal" | "high";
export type RuleScope = "session" | "global";
export type NotifyKind = "approval_requested" | "session_done" | "session_error" | "quota_early_reset";
export type QuotaStatus = "ok" | "unavailable" | "auth_required" | "rate_limited" | "error";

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
  reset_credits?: ResetCredits | null;
}

export interface AccountAnalytics {
  accounts: Record<string, AccountDetail>;
  incidents: Record<string, ServiceIncident>;
  relays: RelayView[];
}

export interface AccountDetail {
  stale: boolean;
  windows: WindowOutlook[];
  plan_value: PlanValue | null;
}

export interface PlanValue {
  tier: string;
  monthly_usd: number;
  api_value_usd: number;
  value_multiple: number;
  partial: boolean;
  advice: { upgrade: boolean; tier: string; monthly_usd: number } | null;
}

export interface ServiceIncident {
  status: string;
  components: string[];
  incident: string | null;
  page: string;
  checked_at_ms: number;
}

export type RelayKind = "auto" | "open_router" | "new_api" | "sub2_api" | "custom";

export interface RelaySettings {
  enabled: boolean;
  kind: RelayKind;
  custom: {
    endpoint: string;
    balance_pointer: string;
    divisor: number;
    currency: "USD" | "CNY";
    key_header: string | null;
  } | null;
}

export interface RelayView {
  host: string;
  agents: AgentKind[];
  detected_kind: RelayKind | null;
  has_key: boolean;
  group_ratio: number | null;
  priced_models: number;
  manual?: boolean;
}

export interface HotkeyBindingStatus {
  action: HotkeyAction;
  shortcut: string;
  registered: boolean;
  error: string | null;
}

export interface VisualConfigPatch {
  hud_mode?: HudMode;
  appearance?: AppearanceMode;
  glow_style?: GlowStyle;
  glow_effect?: GlowEffect;
  living_bots?: boolean;
  theme?: ThemePreset;
  surface_opacity?: number;
  motion_level?: MotionLevel;
  glow_mode?: GlowMode;
  glow_warn_pct?: number;
  glow_danger_pct?: number;
  rail_auto_hide?: boolean;
  rail_snap_mode?: RailSnapMode;
  usage_style?: UsageStyle;
  mark_size?: number;
  logo_spacing?: number;
  ring_width?: number;
  separates_agents?: boolean;
  grey_numbers?: boolean;
  grey_number_opacity?: number;
  shortest_window_first?: boolean;
  panel_density?: PanelDensity;
  panel_sections?: string[];
  panel_show_reset?: boolean;
  agent_order?: string[];
  quota_display?: QuotaDisplay;
  show_messages?: boolean;
  show_requests?: boolean;
  show_agent_flights?: boolean;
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
  hud_mode?: HudMode;
  appearance?: AppearanceMode;
  glow_style?: GlowStyle;
  glow_effect?: GlowEffect;
  living_bots?: boolean;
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
  clipboard_watch: boolean;
  language: LanguagePref;
  relay_settings?: Record<string, RelaySettings>;
  price_region?: PriceRegion;
  fx_cny_per_usd?: number;
  custom_prices?: Record<string, CustomPrice>;
  relay_multipliers?: Record<string, number>;
  ledger_retention_days?: number;
  usage_style: UsageStyle;
  mark_size: number;
  logo_spacing: number;
  ring_width: number;
  separates_agents: boolean;
  grey_numbers: boolean;
  grey_number_opacity: number;
  shortest_window_first: boolean;
  panel_density: PanelDensity;
  panel_sections: string[];
  panel_show_reset: boolean;
  agent_order: string[];
  quota_display: QuotaDisplay;
  show_messages: boolean;
  show_requests: boolean;
  show_agent_flights: boolean;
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
  reply_preview?: ReplyPreview | null;
}

export interface HudNotificationEvent {
  kind: NotifyKind;
  agent: AgentKind;
  title: string;
  body: string;
  high_risk: boolean;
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
  generated_at_ms?: number;
  sessions: SessionView[];
  approvals: ApprovalRequest[];
  native_receipts?: NativeReceipt[];
  config: HudConfig;
  hook_exe_path: string | null;
  pipe_name: string;
  history: ApprovalHistoryEntry[];
  rules: AllowRuleView[];
  usage: UsageSummary;
  accounts: AccountQuotaView[];
  account_analytics?: AccountAnalytics;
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
