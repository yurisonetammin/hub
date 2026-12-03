//! Session-usage, heatmap and price-list view types for the ledger UI.
use serde::{Deserialize, Serialize};

use super::{AgentKind, PriceCurrency, PriceOrigin, PriceRegion, StatisticsTotals, TokenBreakdown};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionUsageRef {
    pub agent: AgentKind,
    pub session_id: String,
    pub project: String,
    pub model: String,
    pub tokens: TokenBreakdown,
    pub total_tokens: u64,
    pub cost_usd: f64,
    pub calls: u64,
    pub first_at_ms: i64,
    pub last_at_ms: i64,
    pub cache_hit_rate: f64,
    #[serde(default)]
    pub parent_session_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub client_surface: Option<String>,
    #[serde(default)]
    pub turn_count: usize,
    #[serde(default)]
    pub context_used: u64,
    #[serde(default)]
    pub context_window: u64,
    #[serde(default)]
    pub turn_bars: Vec<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnCall {
    pub at_ms: i64,
    pub model: String,
    pub tokens: TokenBreakdown,
    pub total_tokens: u64,
    pub cost_usd: f64,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub tools: Vec<String>,
    /// Prompt tokens of this call: input + cache_read + cache_write.
    pub context_used: u64,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub provider: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnInfo {
    /// `t{start_ms}` for prompt-delimited turns, `p{start_ms}` for period fallback.
    pub id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub tokens: TokenBreakdown,
    pub total_tokens: u64,
    pub cost_usd: f64,
    pub calls: usize,
    /// Prompt tokens of the latest call inside the turn.
    pub context_used: u64,
    pub context_window: u64,
    /// context_used / context_window (0..1).
    pub context_pct: f64,
    pub compacted: bool,
    pub cache_hit_rate: f64,
    pub calls_detail: Vec<TurnCall>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionUsageDetail {
    pub agent: AgentKind,
    pub session_id: String,
    pub project: String,
    pub model: String,
    pub first_at_ms: i64,
    pub last_at_ms: i64,
    pub totals: StatisticsTotals,
    pub context_window: u64,
    /// How turns were delimited: user prompts, or 15-minute periods as fallback.
    pub turns_by: &'static str,
    pub turns: Vec<TurnInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatmapDay {
    pub date: String,
    pub tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatmapResponse {
    pub from_ms: i64,
    pub to_ms: i64,
    /// 7x24 grid, Monday-first, local time; per-cell total tokens.
    pub weekly: Vec<Vec<u64>>,
    pub weekly_peak: u64,
    /// Day-level totals for the last 365 days (oldest first).
    pub yearly: Vec<HeatmapDay>,
    pub yearly_peak: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceListEntry {
    pub model: String,
    #[serde(default)]
    pub provider: Option<String>,
    pub currency: PriceCurrency,
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub origin: PriceOrigin,
    #[serde(default)]
    pub is_custom: bool,
    pub tokens_30d: u64,
    pub cost_30d_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelayPriceInfo {
    pub host: String,
    pub multiplier: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceListResponse {
    pub entries: Vec<PriceListEntry>,
    pub relays: Vec<RelayPriceInfo>,
    pub region: PriceRegion,
    pub fx_cny_per_usd: f64,
}
