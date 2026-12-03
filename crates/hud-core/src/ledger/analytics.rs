//! Query layer over the SQLite ledger: summaries, range statistics, per-session
//! turn breakdowns, heatmaps, the price list and CSV export. All costs are
//! derived at query time from the configured price chain (custom → relay →
//! multiplier → catalog), so price changes re-price history without rewrites.
//!
//! Query entry points live in submodules (`summary`, `statistics`, `sessions`,
//! `reports`, `export`) as `impl UsageStore` blocks.
use super::pricing::{self, ResolvedRates};
use crate::protocol::{AgentKind, CustomPrice, PriceRegion, TokenBreakdown, UsageBreakdownItem};
use crate::agents::eco::plans_relays::RelayReadings;
use chrono::{Datelike, Duration, Local, TimeZone};
use std::collections::BTreeMap;
use std::str::FromStr;

mod export;
mod reports;
mod sessions;
mod statistics;
mod statistics_helpers;
mod summary;
pub(crate) mod window_metrics;

/// Everything cost resolution needs, captured from `HudConfig` + relay readings.
#[derive(Clone, Copy)]
pub struct PriceCtx<'a> {
    pub custom_prices: &'a BTreeMap<String, CustomPrice>,
    pub relay_multipliers: &'a BTreeMap<String, f64>,
    pub relays: Option<&'a RelayReadings>,
    pub region: PriceRegion,
    pub fx_cny_per_usd: f64,
}

impl<'a> PriceCtx<'a> {
    pub fn rates(
        &self,
        agent: AgentKind,
        provider: &str,
        model: &str,
        is_local_free: bool,
    ) -> ResolvedRates {
        self.rates_tiered(agent, provider, model, is_local_free, 0)
    }

    /// Rates with long-context tier selection: `tier_prompt` is the largest
    /// prompt seen for the model, which activates catalog volume tiers.
    pub fn rates_tiered(
        &self,
        agent: AgentKind,
        provider: &str,
        model: &str,
        is_local_free: bool,
        tier_prompt: u64,
    ) -> ResolvedRates {
        pricing::resolve_rates(
            self.custom_prices,
            self.relay_multipliers,
            self.relays,
            agent,
            opt_str(provider),
            model,
            is_local_free,
            self.region,
            tier_prompt,
        )
    }

    pub fn cost(
        &self,
        agent: AgentKind,
        provider: &str,
        model: &str,
        is_local_free: bool,
        tokens: &TokenBreakdown,
    ) -> f64 {
        let rates = self.rates(agent, provider, model, is_local_free);
        pricing::cost_usd(&rates, self.fx_cny_per_usd, tokens)
    }
}

fn opt_str(s: &str) -> Option<&str> {
    if s.trim().is_empty() { None } else { Some(s) }
}

#[derive(Debug, Clone, Default)]
struct Sums {
    input: u64,
    output: u64,
    reasoning: u64,
    cache_read: u64,
    cache_write: u64,
    calls: u64,
}

impl Sums {
    fn tokens(&self) -> TokenBreakdown {
        TokenBreakdown {
            input: self.input,
            output: self.output,
            reasoning: self.reasoning,
            cache_read: self.cache_read,
            cache_write: self.cache_write,
        }
    }
    fn total(&self) -> u64 {
        self.input + self.output + self.reasoning + self.cache_read + self.cache_write
    }
    fn add(&mut self, input: i64, output: i64, reasoning: i64, cache_read: i64, cache_write: i64) {
        self.input += input.max(0) as u64;
        self.output += output.max(0) as u64;
        self.reasoning += reasoning.max(0) as u64;
        self.cache_read += cache_read.max(0) as u64;
        self.cache_write += cache_write.max(0) as u64;
    }
}

fn row_sums(r: &rusqlite::Row<'_>, offset: usize) -> rusqlite::Result<Sums> {
    let g = |i: usize| -> rusqlite::Result<i64> { r.get(offset + i) };
    let mut sums = Sums::default();
    sums.add(g(0)?, g(1)?, g(2)?, g(3)?, g(4)?);
    sums.calls = g(5)?.max(0) as u64;
    Ok(sums)
}

// ---------------------------------------------------------------- helpers

/// Caches resolved rates per (agent, provider, model, free-tier) within one
/// query pass. Long-context tiers come from `tier_prompts` — the largest prompt
/// observed per (agent, model) — so catalog volume tiers apply when applicable.
struct RateCache<'a> {
    pricing: PriceCtx<'a>,
    tier_prompts: BTreeMap<(String, String), u64>,
    map: std::sync::Mutex<BTreeMap<(String, String, String, bool), ResolvedRates>>,
}

impl<'a> RateCache<'a> {
    fn new(pricing: PriceCtx<'a>, tier_prompts: BTreeMap<(String, String), u64>) -> Self {
        Self { pricing, tier_prompts, map: std::sync::Mutex::new(BTreeMap::new()) }
    }

    fn rates(&self, agent: &AgentKind, provider: &str, model: &str, is_local_free: bool) -> ResolvedRates {
        let key = (
            agent.cli_arg().to_string(),
            provider.to_string(),
            model.to_string(),
            is_local_free,
        );
        if let Ok(map) = self.map.lock() {
            if let Some(rates) = map.get(&key) {
                return *rates;
            }
        }
        let tier_prompt = self
            .tier_prompts
            .get(&(agent.cli_arg().to_string(), model.to_string()))
            .copied()
            .unwrap_or(0);
        let rates = self.pricing.rates_tiered(*agent, provider, model, is_local_free, tier_prompt);
        if let Ok(mut map) = self.map.lock() {
            map.insert(key, rates);
        }
        rates
    }

    fn cost(&self, agent: &str, provider: &str, model: &str, is_local_free: bool, tokens: TokenBreakdown) -> f64 {
        let Ok(agent) = AgentKind::from_str(agent) else { return 0.0 };
        let rates = self.rates(&agent, provider, model, is_local_free);
        pricing::cost_usd(&rates, self.pricing.fx_cny_per_usd, &tokens)
    }

    /// Returns `(unified_usd, usd_only, cny_only)` for one usage rollup row.
    fn cost_split(
        &self,
        agent: &str,
        provider: &str,
        model: &str,
        is_local_free: bool,
        tokens: TokenBreakdown,
    ) -> (f64, f64, f64) {
        let Ok(agent) = AgentKind::from_str(agent) else {
            return (0.0, 0.0, 0.0);
        };
        let rates = self.rates(&agent, provider, model, is_local_free);
        let native = (tokens.input as f64 * rates.input
            + (tokens.output + tokens.reasoning) as f64 * rates.output
            + tokens.cache_read as f64 * rates.cache_read
            + tokens.cache_write as f64 * rates.cache_write)
            / 1_000_000.0;
        let unified_usd = pricing::cost_usd(&rates, self.pricing.fx_cny_per_usd, &tokens);
        match rates.currency {
            crate::protocol::PriceCurrency::Usd => (unified_usd, native, 0.0),
            crate::protocol::PriceCurrency::Cny => (unified_usd, 0.0, native),
        }
    }
}

/// Largest prompt ever observed per (agent, model) — one indexed query.
pub(crate) fn largest_contexts(conn: &rusqlite::Connection) -> BTreeMap<(String, String), u64> {
    let Ok(mut stmt) = conn.prepare("SELECT agent, model, largest FROM model_context") else {
        return BTreeMap::new();
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
            r.get::<_, i64>(2)?.max(0) as u64,
        ))
    }) else {
        return BTreeMap::new();
    };
    rows.flatten().collect()
}

fn hit_rate(sums: &Sums) -> f64 {
    let prompt = sums.input + sums.cache_read + sums.cache_write;
    if prompt > 0 {
        sums.cache_read as f64 / prompt as f64
    } else {
        0.0
    }
}

fn agent_label(agent: &str) -> String {
    AgentKind::from_str(agent)
        .map(|k| k.label().to_string())
        .unwrap_or_else(|_| agent.to_string())
}

/// (total_tokens, cost_usd, calls) accumulation keyed by breakdown dimension.
type BreakdownMap = BTreeMap<String, (u64, f64, u64)>;

fn accumulate(map: &mut BreakdownMap, key: String, tokens: u64, cost: f64, calls: u64) {
    let entry = map.entry(key).or_default();
    entry.0 += tokens;
    entry.1 += cost;
    entry.2 += calls;
}

fn sort_breakdown(map: BreakdownMap) -> Vec<UsageBreakdownItem> {
    let mut list: Vec<UsageBreakdownItem> = map
        .into_iter()
        .map(|(key, (total_tokens, cost_usd, calls))| UsageBreakdownItem {
            key,
            total_tokens,
            cost_usd,
            events_count: calls as usize,
        })
        .collect();
    list.sort_by(|a, b| {
        b.cost_usd
            .partial_cmp(&a.cost_usd)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.total_tokens.cmp(&a.total_tokens))
    });
    list
}

fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Aligns a 15-minute bucket start to the query bucket width. Daily and weekly
/// buckets align to local midnight / Monday; shorter buckets stay UTC-aligned.
fn align_bucket(bucket_15m_start: i64, bucket_minutes: i64) -> i64 {
    if bucket_minutes < 1440 {
        let bucket_ms = bucket_minutes * 60_000;
        bucket_15m_start - bucket_15m_start.rem_euclid(bucket_ms)
    } else if bucket_minutes == 1440 {
        let local = Local
            .timestamp_millis_opt(bucket_15m_start)
            .single()
            .unwrap_or_else(Local::now);
        let midnight = local.date_naive().and_hms_opt(0, 0, 0).unwrap();
        local
            .timezone()
            .from_local_datetime(&midnight)
            .single()
            .map(|dt| dt.timestamp_millis())
            .unwrap_or(bucket_15m_start)
    } else {
        // Weekly: align to Monday 00:00 local.
        let local = Local
            .timestamp_millis_opt(bucket_15m_start)
            .single()
            .unwrap_or_else(Local::now);
        let days_from_monday = local.weekday().num_days_from_monday() as i64;
        let date = local.date_naive() - Duration::days(days_from_monday);
        let midnight = date.and_hms_opt(0, 0, 0).unwrap();
        local
            .timezone()
            .from_local_datetime(&midnight)
            .single()
            .map(|dt| dt.timestamp_millis())
            .unwrap_or(bucket_15m_start)
    }
}

/// Index of the turn containing `at_ms`: the latest bound start <= at_ms.
fn turn_index(bounds: &[(i64, String)], at_ms: i64) -> usize {
    match bounds.binary_search_by(|(start, _)| start.cmp(&at_ms)) {
        Ok(i) => i,
        Err(0) => 0,
        Err(i) => i - 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn align_bucket_matches_local_midnight_and_monday() {
        let now = Local::now();
        let ms = now.timestamp_millis();
        let daily = align_bucket(ms - ms.rem_euclid(900_000), 1440);
        let local_midnight = now
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_local_timezone(now.timezone())
            .single()
            .unwrap()
            .timestamp_millis();
        assert_eq!(daily, local_midnight);
    }

    #[test]
    fn turn_index_picks_latest_prompt_at_or_before_call() {
        let bounds = vec![(100, "t100".into()), (200, "t200".into())];
        assert_eq!(turn_index(&bounds, 150), 0);
        assert_eq!(turn_index(&bounds, 200), 1);
        assert_eq!(turn_index(&bounds, 999), 1);
        assert_eq!(turn_index(&bounds, 50), 0);
    }
}
