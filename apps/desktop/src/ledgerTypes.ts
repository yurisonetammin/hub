// Ledger analytics view types (SQLite-backed queries) — split from types.ts.
import type { AgentKind } from "./types";

export type PriceRegion = "international" | "china";
// ---- Ledger analytics (SQLite-backed queries) ----

export type PriceCurrency = "usd" | "cny";
export type PriceOrigin = "catalog" | "relay" | "multiplier" | "custom" | "local";
export type LedgerRange = "today" | "last7d" | "last30d" | "last90d" | "last1y";

export interface CustomPrice {
  currency?: PriceCurrency;
  input?: number;
  output?: number;
  cache_read?: number;
  cache_write?: number;
}

export interface TokenBreakdown {
  input: number;
  output: number;
  reasoning: number;
  cache_read: number;
  cache_write: number;
}

export interface StatisticsBucket {
  bucket_start_ms: number;
  tokens: TokenBreakdown;
  total_tokens: number;
  selected_tokens: number;
  cost_usd: number;
  calls: number;
  by_agent: Record<string, number>;
}

export interface StatisticsTotals {
  tokens: TokenBreakdown;
  total_tokens: number;
  cost_usd: number;
  calls: number;
  cache_hit_rate: number;
}

export interface StatisticsPrevious {
  total_tokens: number;
  selected_tokens: number;
  cost_usd: number;
  cost_cny: number;
  calls: number;
  session_count: number;
  cache_hit_rate: number;
}

export interface ModelUsageStat {
  model: string;
  tokens: TokenBreakdown;
  total_tokens: number;
  cost_usd: number;
  calls: number;
  cache_hit_rate: number;
  context_window: number;
}

export interface AgentUsageDetail {
  agent: string;
  tokens: TokenBreakdown;
  selected_tokens: number;
  cost_usd: number;
  cost_cny: number;
  session_count: number;
  calls: number;
  models: ModelUsageStat[];
  series: number[];
}

export interface ActivityStreak {
  active_days: number;
  span_days: number;
  first_date: string | null;
  avg_active_day_tokens: number;
  peak_day_date: string | null;
  peak_day_tokens: number;
  current_streak_days: number;
  longest_streak_days: number;
}

export interface StatisticsQuery {
  range?: LedgerRange;
  agent?: string | null;
  model?: string | null;
  project?: string | null;
  bucket_minutes?: number;
  exclude_cache_read?: boolean;
  day?: string | null;
}

export interface StatisticsResponse {
  from_ms: number;
  to_ms: number;
  bucket_minutes: number;
  buckets: StatisticsBucket[];
  totals: StatisticsTotals;
  selected_tokens: number;
  by_agent: UsageBreakdownItem[];
  by_model: UsageBreakdownItem[];
  by_project: UsageBreakdownItem[];
  models: ModelUsageStat[];
  context_used_max: number;
  previous: StatisticsPrevious | null;
  session_count: number;
  cost_usd_only: number;
  cost_cny_only: number;
  agent_details: AgentUsageDetail[];
  streak: ActivityStreak;
}

export interface SessionUsageRef {
  agent: AgentKind;
  session_id: string;
  project: string;
  model: string;
  tokens: TokenBreakdown;
  total_tokens: number;
  cost_usd: number;
  calls: number;
  first_at_ms: number;
  last_at_ms: number;
  cache_hit_rate: number;
  parent_session_id?: string | null;
  title?: string | null;
  cwd?: string | null;
  client_surface?: string | null;
  turn_count?: number;
  context_used?: number;
  context_window?: number;
  turn_bars?: number[];
}

export interface TurnCall {
  at_ms: number;
  model: string;
  tokens: TokenBreakdown;
  total_tokens: number;
  cost_usd: number;
  duration_ms?: number | null;
  tools?: string[];
  context_used: number;
  context_window?: number | null;
  provider?: string | null;
}

export interface TurnInfo {
  id: string;
  start_ms: number;
  end_ms: number;
  tokens: TokenBreakdown;
  total_tokens: number;
  cost_usd: number;
  calls: number;
  context_used: number;
  context_window: number;
  context_pct: number;
  compacted: boolean;
  cache_hit_rate: number;
  calls_detail: TurnCall[];
}

export interface SessionUsageDetail {
  agent: AgentKind;
  session_id: string;
  project: string;
  model: string;
  first_at_ms: number;
  last_at_ms: number;
  totals: StatisticsTotals;
  context_window: number;
  turns_by: "prompt" | "period";
  turns: TurnInfo[];
}

export interface HeatmapDay {
  date: string;
  tokens: number;
  cost_usd: number;
}

export interface HeatmapResponse {
  from_ms: number;
  to_ms: number;
  weekly: number[][];
  weekly_peak: number;
  yearly: HeatmapDay[];
  yearly_peak: number;
}

export interface PriceListEntry {
  model: string;
  provider?: string | null;
  currency: PriceCurrency;
  input: number;
  output: number;
  cache_read: number;
  cache_write: number;
  origin: PriceOrigin;
  is_custom?: boolean;
  tokens_30d: number;
  cost_30d_usd: number;
}

export interface RelayPriceInfo {
  host: string;
  multiplier: number;
}

export interface PriceListResponse {
  entries: PriceListEntry[];
  relays: RelayPriceInfo[];
  region: PriceRegion;
  fx_cny_per_usd: number;
}

// Legacy snapshot summary types (kept in sync with UsageSummary on the backend).
export interface DailyUsageBucket {
  date: string;
  total_tokens: number;
  input_tokens: number;
  output_tokens: number;
  cache_tokens: number;
  cost_usd: number;
  reasoning_tokens?: number;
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
  cache_hit_rate_30d?: number;
}

// Quota reset credits & per-window analytics metrics (re-exported from types.ts).
export interface ResetCreditItem {
  id: string;
  expires_at_ms: number | null;
}

export interface ResetCredits {
  available_count: number;
  earliest_expires_at_ms: number | null;
  credits: ResetCreditItem[];
}

export type WindowBudgetStatus = "ahead" | "behind" | "on_track";

export interface WindowBudget {
  expected_used_pct: number;
  pace_delta_pct: number;
  status: WindowBudgetStatus;
}

export interface WindowSampling {
  elapsed_secs: number;
  required_secs: number;
  after_reset: boolean;
}

export interface WindowReplyRate {
  tokens_per_second: number;
  calls: number;
  tokens_out: number;
  lower_bound: boolean;
}

export interface WindowConsumed {
  used: number;
  capacity: number | null;
  unit: string;
  calls?: number;
  tokens_per_hour?: number | null;
  observed_from_ms?: number | null;
}

export interface WindowOutlook {
  burn_pct_per_hour: number | null;
  exhaustion_at_ms: number | null;
  cycle_estimate: boolean;
  early_reset_at_ms: number | null;
  history?: { at_ms: number; used_pct: number }[];
  window_duration_ms?: number | null;
  projected_pct?: number | null;
  runs_out_before_reset?: boolean;
  budget?: WindowBudget | null;
  sampling?: WindowSampling | null;
  reply_rate?: WindowReplyRate | null;
  consumed?: WindowConsumed | null;
}
