use super::{
    accumulate, agent_label, largest_contexts, row_sums, sort_breakdown, PriceCtx, RateCache,
};
use crate::ledger::store::UsageStore;
use crate::protocol::{DailyUsageBucket, UsageSummary};
use chrono::{Duration, Local, Utc};
use std::collections::BTreeMap;

/// Pre-aggregated 15-minute bucket rollups: same column order as `SELECT_SUMS`
/// but `calls` comes from the bucket counter instead of `COUNT(*)`.
const SELECT_BUCKET_SUMS: &str =
    "SUM(input), SUM(output), SUM(reasoning), SUM(cache_read), SUM(cache_write), SUM(calls)";

impl UsageStore {
    // ------------------------------------------------------------- summaries

    /// Snapshot summary: today / last-5h / last-30d totals, 30 daily buckets and
    /// per-agent / per-model / per-project breakdowns. Reads the pre-aggregated
    /// `usage_bucket` rollups, never the raw event table.
    pub fn summarize(&self, daily_budget_usd: f64, pricing: &PriceCtx<'_>) -> UsageSummary {
        let conn = &self.conn;
        let now_local = Local::now();
        let today_str = now_local.format("%Y-%m-%d").to_string();
        let now_ms = Utc::now().timestamp_millis();
        let window_5h_ms = now_ms - 5 * 3_600_000;
        let window_30d_ms = now_ms - 30 * 86_400_000;

        let mut daily: Vec<DailyUsageBucket> = (0..30)
            .rev()
            .map(|offset| {
                let d = (now_local.date_naive() - Duration::days(offset))
                    .format("%Y-%m-%d")
                    .to_string();
                DailyUsageBucket {
                    date: d,
                    total_tokens: 0,
                    input_tokens: 0,
                    output_tokens: 0,
                    cache_tokens: 0,
                    cost_usd: 0.0,
                    reasoning_tokens: 0,
                }
            })
            .collect();

        let (mut today_tokens, mut last_5h_tokens, mut last_30d_tokens) = (0u64, 0u64, 0u64);
        let (mut today_cost, mut last_5h_cost, mut last_30d_cost) = (0.0, 0.0, 0.0);
        let (mut by_agent, mut by_model, mut by_project) =
            (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let mut cache_read_30d = 0u64;
        let mut prompt_30d = 0u64;

        let rate_cache = RateCache::new(*pricing, largest_contexts(conn));

        // One 30-day pass over the daily rollups drives the daily chart, the 30d
        // totals and the per-agent / per-model breakdowns.
        if let Ok(mut stmt) = conn.prepare(&format!(
            "SELECT date, agent, COALESCE(provider,''), model, is_local_free, {SELECT_BUCKET_SUMS}
             FROM usage_bucket WHERE at_ms >= ?1
             GROUP BY date, agent, provider, model, is_local_free"
        )) {
            if let Ok(rows) = stmt.query_map(rusqlite::params![window_30d_ms], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)? != 0,
                    row_sums(r, 5)?,
                ))
            }) {
                for (date, agent, provider, model, is_local_free, sums) in rows.flatten() {
                    let cost = rate_cache.cost(&agent, &provider, &model, is_local_free, sums.tokens());
                    let total = sums.total();
                    last_30d_tokens += total;
                    last_30d_cost += cost;
                    prompt_30d += sums.input + sums.cache_read + sums.cache_write;
                    cache_read_30d += sums.cache_read;
                    accumulate(&mut by_agent, agent_label(&agent), total, cost, sums.calls);
                    accumulate(&mut by_model, model.clone(), total, cost, sums.calls);
                    if let Some(bucket) = daily.iter_mut().find(|b| b.date == date) {
                        bucket.total_tokens += total;
                        bucket.input_tokens += sums.input;
                        bucket.output_tokens += sums.output + sums.reasoning;
                        bucket.cache_tokens += sums.cache_read + sums.cache_write;
                        bucket.reasoning_tokens += sums.reasoning;
                        bucket.cost_usd += cost;
                    }
                }
            }
        }

        // Today totals (local day, via the indexed date column).
        if let Ok(mut stmt) = conn.prepare(&format!(
            "SELECT agent, COALESCE(provider,''), model, is_local_free, {SELECT_BUCKET_SUMS}
             FROM usage_bucket WHERE date = ?1
             GROUP BY agent, provider, model, is_local_free"
        )) {
            if let Ok(rows) = stmt.query_map(rusqlite::params![today_str], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)? != 0,
                    row_sums(r, 4)?,
                ))
            }) {
                for (agent, provider, model, is_local_free, sums) in rows.flatten() {
                    today_cost += rate_cache.cost(&agent, &provider, &model, is_local_free, sums.tokens());
                    today_tokens += sums.total();
                }
            }
        }

        // Last-5h totals.
        if let Ok(mut stmt) = conn.prepare(&format!(
            "SELECT agent, COALESCE(provider,''), model, is_local_free, {SELECT_BUCKET_SUMS}
             FROM usage_bucket WHERE at_ms >= ?1
             GROUP BY agent, provider, model, is_local_free"
        )) {
            if let Ok(rows) = stmt.query_map(rusqlite::params![window_5h_ms], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)? != 0,
                    row_sums(r, 4)?,
                ))
            }) {
                for (agent, provider, model, is_local_free, sums) in rows.flatten() {
                    last_5h_cost += rate_cache.cost(&agent, &provider, &model, is_local_free, sums.tokens());
                    last_5h_tokens += sums.total();
                }
            }
        }

        // Per-project breakdown.
        if let Ok(mut stmt) = conn.prepare(&format!(
            "SELECT project, agent, COALESCE(provider,''), model, is_local_free, {SELECT_BUCKET_SUMS}
             FROM usage_bucket WHERE at_ms >= ?1
             GROUP BY project, agent, provider, model, is_local_free"
        )) {
            if let Ok(rows) = stmt.query_map(rusqlite::params![window_30d_ms], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)? != 0,
                    row_sums(r, 5)?,
                ))
            }) {
                for (project, agent, provider, model, is_local_free, sums) in rows.flatten() {
                    let cost = rate_cache.cost(&agent, &provider, &model, is_local_free, sums.tokens());
                    let project = if project.trim().is_empty() { "未知项目".to_string() } else { project };
                    accumulate(&mut by_project, project, sums.total(), cost, sums.calls);
                }
            }
        }

        let safe_budget = daily_budget_usd.max(0.01);
        UsageSummary {
            today_tokens,
            today_cost_usd: today_cost,
            last_5h_tokens,
            last_5h_cost_usd: last_5h_cost,
            last_30d_tokens,
            last_30d_cost_usd: last_30d_cost,
            daily_budget_usd: safe_budget,
            budget_ratio: today_cost / safe_budget,
            daily,
            by_agent: sort_breakdown(by_agent),
            by_model: sort_breakdown(by_model),
            by_project: sort_breakdown(by_project),
            cache_hit_rate_30d: if prompt_30d > 0 {
                cache_read_30d as f64 / prompt_30d as f64
            } else {
                0.0
            },
        }
    }
}
