//! Usage records and analytics view types for the ledger subsystem.
//!
//! Split out of `protocol.rs` to keep files small; re-exported from the crate
//! root through `protocol::*`.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::AgentKind;

/// Billing region used when resolving built-in catalog prices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PriceRegion {
    #[default]
    International,
    China,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PriceCurrency {
    #[default]
    Usd,
    Cny,
}

/// Where a resolved unit price came from (highest precedence first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PriceOrigin {
    #[default]
    Catalog,
    Relay,
    Multiplier,
    Custom,
    Local,
}

/// Custom unit price for one model, per 1M tokens.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomPrice {
    #[serde(default)]
    pub currency: PriceCurrency,
    #[serde(default)]
    pub input: f64,
    #[serde(default)]
    pub output: f64,
    #[serde(default)]
    pub cache_read: f64,
    #[serde(default)]
    pub cache_write: f64,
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
    #[serde(default)]
    pub reasoning_tokens: u64,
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
    /// Cache read share of prompt tokens over the last 30 days (0..1).
    #[serde(default)]
    pub cache_hit_rate_30d: f64,
}

/// The five tracked token kinds shared by every analytics view.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct TokenBreakdown {
    pub input: u64,
    pub output: u64,
    pub reasoning: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl TokenBreakdown {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.reasoning + self.cache_read + self.cache_write
    }
    /// Selected tokens honoring `exclude_cache_read`.
    pub fn selected(&self, exclude_cache_read: bool) -> u64 {
        if exclude_cache_read {
            self.input + self.output + self.reasoning + self.cache_write
        } else {
            self.total()
        }
    }
    /// Prompt-side tokens: fresh input plus everything that re-enters the context.
    pub fn prompt(&self) -> u64 {
        self.input + self.cache_read + self.cache_write
    }
    pub fn cache(&self) -> u64 {
        self.cache_read + self.cache_write
    }
}

/// Predefined ledger query windows (mirrors the statistics dashboard ranges).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LedgerRange {
    Today,
    #[default]
    Last7d,
    Last30d,
    Last90d,
    Last1y,
}

impl LedgerRange {
    pub fn window_ms(self, now_ms: i64, local: chrono::DateTime<chrono::Local>) -> (i64, i64) {
        match self {
            LedgerRange::Today => {
                let start_of_day = local
                    .date_naive()
                    .and_hms_opt(0, 0, 0)
                    .and_then(|d| d.and_local_timezone(local.timezone()).single())
                    .map(|d| d.timestamp_millis())
                    .unwrap_or(now_ms - 86_400_000);
                (start_of_day, now_ms)
            }
            LedgerRange::Last7d => (now_ms - 7 * 86_400_000, now_ms),
            LedgerRange::Last30d => (now_ms - 30 * 86_400_000, now_ms),
            LedgerRange::Last90d => (now_ms - 90 * 86_400_000, now_ms),
            LedgerRange::Last1y => (now_ms - 365 * 86_400_000, now_ms),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StatisticsQuery {
    #[serde(default)]
    pub range: LedgerRange,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    /// Override bucket width in minutes (15/30/60/1440); defaults depend on range.
    #[serde(default)]
    pub bucket_minutes: Option<u32>,
    /// Exclude cache-read tokens from `selected_tokens` and stacked series.
    #[serde(default)]
    pub exclude_cache_read: bool,
    /// Optional single local day (`YYYY-MM-DD`); narrows range to that day when set.
    #[serde(default)]
    pub day: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatisticsBucket {
    pub bucket_start_ms: i64,
    pub tokens: TokenBreakdown,
    pub total_tokens: u64,
    #[serde(default)]
    pub selected_tokens: u64,
    pub cost_usd: f64,
    pub calls: u64,
    /// Selected token count per agent in this bucket (for stacked bar charts).
    #[serde(default)]
    pub by_agent: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatisticsTotals {
    pub tokens: TokenBreakdown,
    pub total_tokens: u64,
    pub cost_usd: f64,
    pub calls: u64,
    /// cache_read / prompt tokens over the queried window (0..1).
    pub cache_hit_rate: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StatisticsPrevious {
    pub total_tokens: u64,
    #[serde(default)]
    pub selected_tokens: u64,
    pub cost_usd: f64,
    #[serde(default)]
    pub cost_cny: f64,
    pub calls: u64,
    pub session_count: usize,
    pub cache_hit_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelUsageStat {
    pub model: String,
    pub tokens: TokenBreakdown,
    pub total_tokens: u64,
    pub cost_usd: f64,
    pub calls: u64,
    pub cache_hit_rate: f64,
    /// Best-known context window for this model (reported > catalog > 0).
    pub context_window: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentUsageDetail {
    pub agent: String,
    pub tokens: TokenBreakdown,
    pub selected_tokens: u64,
    pub cost_usd: f64,
    pub cost_cny: f64,
    pub session_count: usize,
    pub calls: u64,
    pub models: Vec<ModelUsageStat>,
    /// Selected tokens per bucket (aligned 1:1 with `StatisticsResponse.buckets`).
    pub series: Vec<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActivityStreak {
    pub active_days: u32,
    pub span_days: u32,
    pub first_date: Option<String>,
    pub avg_active_day_tokens: u64,
    pub peak_day_date: Option<String>,
    pub peak_day_tokens: u64,
    pub current_streak_days: u32,
    pub longest_streak_days: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatisticsResponse {
    pub from_ms: i64,
    pub to_ms: i64,
    pub bucket_minutes: u32,
    pub buckets: Vec<StatisticsBucket>,
    pub totals: StatisticsTotals,
    #[serde(default)]
    pub selected_tokens: u64,
    pub by_agent: Vec<UsageBreakdownItem>,
    pub by_model: Vec<UsageBreakdownItem>,
    pub by_project: Vec<UsageBreakdownItem>,
    pub models: Vec<ModelUsageStat>,
    /// Largest seen prompt ("context used") for the queried window.
    pub context_used_max: u64,
    #[serde(default)]
    pub previous: Option<StatisticsPrevious>,
    #[serde(default)]
    pub session_count: usize,
    #[serde(default)]
    pub cost_usd_only: f64,
    #[serde(default)]
    pub cost_cny_only: f64,
    #[serde(default)]
    pub agent_details: Vec<AgentUsageDetail>,
    #[serde(default)]
    pub streak: ActivityStreak,
}

