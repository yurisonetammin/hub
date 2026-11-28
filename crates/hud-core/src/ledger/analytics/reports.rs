use super::{
    largest_contexts, row_sums, PriceCtx, RateCache,
};
use crate::ledger::pricing;
use crate::ledger::store::UsageStore;
use crate::protocol::{
    AgentKind, HeatmapDay, HeatmapResponse, PriceListEntry, PriceListResponse, RelayPriceInfo,
};
use chrono::{Datelike, Local, TimeZone, Timelike, Utc};
use std::collections::BTreeMap;
use std::str::FromStr;

/// Bucket rollups: calls counter instead of COUNT(*).
const SELECT_BUCKET_SUMS: &str =
    "SUM(input), SUM(output), SUM(reasoning), SUM(cache_read), SUM(cache_write), SUM(calls)";

impl UsageStore {
    // --------------------------------------------------------------- heatmap

    /// Weekly 7x24 grid (last 30 days, local time) + day-level totals for a year.
    /// Both read the pre-aggregated bucket rollups.
    pub fn heatmap(&self, pricing: &PriceCtx<'_>) -> HeatmapResponse {
        let now_ms = Utc::now().timestamp_millis();
        let from_30d = now_ms - 30 * 86_400_000;
        let from_1y = now_ms - 365 * 86_400_000;

        let mut weekly = vec![vec![0u64; 24]; 7];
        let mut weekly_peak = 0u64;
        if let Ok(mut stmt) = self.conn.prepare(
            "SELECT (at_ms/3600000)*3600000 AS h, SUM(input+output+reasoning+cache_read+cache_write)
             FROM usage_bucket WHERE at_ms >= ?1 GROUP BY h",
        ) {
            if let Ok(rows) = stmt.query_map(rusqlite::params![from_30d], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?.max(0) as u64))
            }) {
                for (hour_ms, tokens) in rows.flatten() {
                    let local = Local
                        .timestamp_millis_opt(hour_ms)
                        .single()
                        .unwrap_or_else(Local::now);
                    let weekday = local.weekday().num_days_from_monday() as usize;
                    let hour = local.hour() as usize;
                    if weekday < 7 && hour < 24 {
                        weekly[weekday][hour] += tokens;
                    }
                }
            }
        }
        for row in &weekly {
            for v in row {
                weekly_peak = weekly_peak.max(*v);
            }
        }

        let mut days: BTreeMap<String, (u64, f64)> = BTreeMap::new();
        if let Ok(mut stmt) = self.conn.prepare(&format!(
            "SELECT date, agent, COALESCE(provider,''), model, is_local_free, {SELECT_BUCKET_SUMS}
             FROM usage_bucket WHERE at_ms >= ?1
             GROUP BY date, agent, provider, model, is_local_free"
        )) {
            if let Ok(rows) = stmt.query_map(rusqlite::params![from_1y], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)? != 0,
                    row_sums(r, 5)?,
                ))
            }) {
                let rate_cache = RateCache::new(*pricing, largest_contexts(&self.conn));
                for (date, agent, provider, model, is_local_free, sums) in rows.flatten() {
                    let cost = rate_cache.cost(&agent, &provider, &model, is_local_free, sums.tokens());
                    let entry = days.entry(date).or_insert((0, 0.0));
                    entry.0 += sums.total();
                    entry.1 += cost;
                }
            }
        }
        let yearly: Vec<HeatmapDay> = days
            .into_iter()
            .map(|(date, (tokens, cost))| HeatmapDay { date, tokens, cost_usd: cost })
            .collect();
        let yearly_peak = yearly.iter().map(|d| d.tokens).max().unwrap_or(0);

        HeatmapResponse {
            from_ms: from_30d,
            to_ms: now_ms,
            weekly,
            weekly_peak,
            yearly,
            yearly_peak,
        }
    }

    // ------------------------------------------------------------ price list

    /// Models actually used in the last 30 days with their resolved unit rates
    /// (bucket rollups; free/local rows resolve to zero-rate `local` origin).
    pub fn price_list(
        &self,
        pricing: &PriceCtx<'_>,
        relay_hosts: &[(String, f64)],
    ) -> PriceListResponse {
        let since_ms = Utc::now().timestamp_millis() - 30 * 86_400_000;
        let sql = format!(
            "SELECT model, agent, COALESCE(provider,''), is_local_free, {SELECT_BUCKET_SUMS}
             FROM usage_bucket WHERE at_ms >= ?1
             GROUP BY model, agent, provider, is_local_free"
        );
        let mut entries: BTreeMap<String, PriceListEntry> = BTreeMap::new();
        if let Ok(mut stmt) = self.conn.prepare(&sql) {
            if let Ok(rows) = stmt.query_map(rusqlite::params![since_ms], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)? != 0,
                    row_sums(r, 4)?,
                ))
            }) {
                let rate_cache = RateCache::new(*pricing, largest_contexts(&self.conn));
                for (model, agent, provider, is_local_free, sums) in rows.flatten() {
                    let Ok(agent) = AgentKind::from_str(&agent) else { continue };
                    let rates = rate_cache.rates(&agent, &provider, &model, is_local_free);
                    let cost = pricing::cost_usd(&rates, pricing.fx_cny_per_usd, &sums.tokens());
                    let is_custom = pricing
                        .custom_prices
                        .keys()
                        .any(|k| k.eq_ignore_ascii_case(&model));
                    let entry = entries.entry(model.clone()).or_insert_with(|| PriceListEntry {
                        model: model.clone(),
                        provider: if provider.is_empty() { None } else { Some(provider.clone()) },
                        currency: rates.currency,
                        input: rates.input,
                        output: rates.output,
                        cache_read: rates.cache_read,
                        cache_write: rates.cache_write,
                        origin: rates.origin,
                        is_custom,
                        tokens_30d: 0,
                        cost_30d_usd: 0.0,
                    });
                    entry.tokens_30d += sums.total();
                    entry.cost_30d_usd += cost;
                }
            }
        }
        let mut list: Vec<PriceListEntry> = entries.into_values().collect();
        list.sort_by(|a, b| {
            b.cost_30d_usd
                .partial_cmp(&a.cost_30d_usd)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.model.cmp(&b.model))
        });
        list.truncate(100);

        let mut relays: Vec<RelayPriceInfo> = relay_hosts
            .iter()
            .map(|(host, mult)| RelayPriceInfo { host: host.clone(), multiplier: *mult })
            .collect();
        relays.sort_by(|a, b| a.host.cmp(&b.host));

        PriceListResponse {
            entries: list,
            relays,
            region: pricing.region,
            fx_cny_per_usd: pricing.fx_cny_per_usd,
        }
    }
}
