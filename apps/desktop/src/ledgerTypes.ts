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
  cost_usd: number;
  calls: number;
}

export interface StatisticsTotals {
  tokens: TokenBreakdown;
  total_tokens: number;
  cost_usd: number;
  calls: number;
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

export interface StatisticsQuery {
  range?: LedgerRange;
  agent?: string | null;
  model?: string | null;
  project?: string | null;
  bucket_minutes?: number;
}

export interface StatisticsResponse {
  from_ms: number;
  to_ms: number;
  bucket_minutes: number;
  buckets: StatisticsBucket[];
  totals: StatisticsTotals;
  by_agent: UsageBreakdownItem[];
  by_model: UsageBreakdownItem[];
  by_project: UsageBreakdownItem[];
  models: ModelUsageStat[];
  context_used_max: number;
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
