use super::{
    align_bucket, hit_rate, largest_contexts, row_sums, PriceCtx, RateCache, Sums,
};
use crate::ledger::pricing;
use crate::ledger::store::{UsageStore, BUCKET_MS};
use crate::protocol::{
    LedgerRange, ModelUsageStat, StatisticsBucket, StatisticsQuery, StatisticsResponse,
    StatisticsTotals, UsageBreakdownItem,
};
use chrono::{Local, Utc};
use std::collections::BTreeMap;

/// Bucket rollups expose their call counter as the sixth aggregate column.
const SELECT_BUCKET_SUMS: &str =
    "SUM(input), SUM(output), SUM(reasoning), SUM(cache_read), SUM(cache_write), SUM(calls)";

impl UsageStore {
    // ------------------------------------------------------------- statistics

    /// Range statistics with re-binned buckets for the analytics dashboard.
    /// Reads pre-aggregated 15-minute rollups; only the peak-context probe and
    /// filtered falls back touch the raw event table.
    pub fn statistics(&self, query: &StatisticsQuery, pricing: &PriceCtx<'_>) -> StatisticsResponse {
        let now_ms = Utc::now().timestamp_millis();
        let (from_ms, to_ms) = query.range.window_ms(now_ms, Local::now());
        let bucket_minutes = query.bucket_minutes.unwrap_or(match query.range {
            LedgerRange::Today => 60,
            LedgerRange::Last7d | LedgerRange::Last30d | LedgerRange::Last90d => 1440,
            LedgerRange::Last1y => 10_080,
        }) as i64;
        let bucket_minutes = bucket_minutes.clamp(15, 10_080);

        let mut filter_sql = String::from("at_ms >= ?1 AND at_ms <= ?2");
        let mut params: Vec<rusqlite::types::Value> = vec![from_ms.into(), to_ms.into()];
        if let Some(ref agent) = query.agent {
            filter_sql.push_str(&format!(" AND agent = ?{}", params.len() + 1));
            params.push(agent.clone().into());
        }
        if let Some(ref model) = query.model {
            filter_sql.push_str(&format!(" AND model = ?{}", params.len() + 1));
            params.push(model.clone().into());
        }
        if let Some(ref project) = query.project {
            filter_sql.push_str(&format!(" AND project = ?{}", params.len() + 1));
            params.push(project.clone().into());
        }
        let param_iter = || rusqlite::params_from_iter(params.iter());

        let rate_cache = RateCache::new(*pricing, largest_contexts(&self.conn));
        let mut buckets: BTreeMap<i64, (Sums, f64)> = BTreeMap::new();
        let mut totals = Sums::default();
        let mut totals_cost = 0.0;

        let sql = format!(
            "SELECT (at_ms/{BUCKET_MS})*{BUCKET_MS}, agent, COALESCE(provider,''), model, is_local_free, {SELECT_BUCKET_SUMS}
             FROM usage_bucket WHERE {filter_sql}
             GROUP BY (at_ms/{BUCKET_MS})*{BUCKET_MS}, agent, provider, model, is_local_free"
        );
        if let Ok(mut stmt) = self.conn.prepare(&sql) {
            if let Ok(rows) = stmt.query_map(param_iter(), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)? != 0,
                    row_sums(r, 5)?,
                ))
            }) {
                for (b15, agent, provider, model, is_local_free, sums) in rows.flatten() {
                    let cost = rate_cache.cost(&agent, &provider, &model, is_local_free, sums.tokens());
                    let aligned = align_bucket(b15, bucket_minutes);
                    let entry = buckets.entry(aligned).or_insert_with(|| (Sums::default(), 0.0));
                    entry.0.add(
                        sums.input as i64,
                        sums.output as i64,
                        sums.reasoning as i64,
                        sums.cache_read as i64,
                        sums.cache_write as i64,
                    );
                    entry.0.calls += sums.calls;
                    entry.1 += cost;
                    totals.add(
                        sums.input as i64,
                        sums.output as i64,
                        sums.reasoning as i64,
                        sums.cache_read as i64,
                        sums.cache_write as i64,
                    );
                    totals.calls += sums.calls;
                    totals_cost += cost;
                }
            }
        }

        let mut context_used_max = 0u64;
        if let Ok(mut stmt) = self.conn.prepare(&format!(
            "SELECT COALESCE(MAX(input + cache_read + cache_write), 0) FROM usage_event WHERE {filter_sql}"
        )) {
            if let Ok(v) = stmt.query_row(param_iter(), |r| r.get::<_, i64>(0)) {
                context_used_max = v.max(0) as u64;
            }
        }

        let by_agent = self.breakdown(&filter_sql, &params, "agent", pricing);
        let by_model = self.breakdown(&filter_sql, &params, "model", pricing);
        let by_project = self.breakdown(&filter_sql, &params, "project", pricing);
        let models = self.model_stats(&filter_sql, &params, pricing);

        StatisticsResponse {
            from_ms,
            to_ms,
            bucket_minutes: bucket_minutes as u32,
            buckets: buckets
                .into_iter()
                .map(|(start, (sums, cost))| StatisticsBucket {
                    bucket_start_ms: start,
                    total_tokens: sums.total(),
                    tokens: sums.tokens(),
                    cost_usd: cost,
                    calls: sums.calls,
                })
                .collect(),
            totals: StatisticsTotals {
                tokens: totals.tokens(),
                total_tokens: totals.total(),
                cost_usd: totals_cost,
                calls: totals.calls,
                cache_hit_rate: hit_rate(&totals),
            },
            by_agent,
            by_model,
            by_project,
            models,
            context_used_max,
        }
    }

    fn breakdown(
        &self,
        filter_sql: &str,
        params: &[rusqlite::types::Value],
        dim: &str,
        pricing: &PriceCtx<'_>,
    ) -> Vec<UsageBreakdownItem> {
        let sql = format!(
            "SELECT {dim}, agent, COALESCE(provider,''), model, is_local_free, {SELECT_BUCKET_SUMS}
             FROM usage_bucket WHERE {filter_sql}
             GROUP BY {dim}, agent, provider, model, is_local_free"
        );
        let Ok(mut stmt) = self.conn.prepare(&sql) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(rusqlite::params_from_iter(params.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)? != 0,
                row_sums(r, 5)?,
            ))
        }) else {
            return Vec::new();
        };
        let mut map: BTreeMap<String, (u64, f64, u64)> = BTreeMap::new();
        let rate_cache = RateCache::new(*pricing, largest_contexts(&self.conn));
        for (key, agent, provider, model, is_local_free, sums) in rows.flatten() {
            let cost = rate_cache.cost(&agent, &provider, &model, is_local_free, sums.tokens());
            let key = if key.trim().is_empty() { "未知".to_string() } else { key };
            let entry = map.entry(key).or_default();
            entry.0 += sums.total();
            entry.1 += cost;
            entry.2 += sums.calls;
        }
        map.into_iter()
            .map(|(key, (total_tokens, cost_usd, calls))| UsageBreakdownItem {
                key,
                total_tokens,
                cost_usd,
                events_count: calls as usize,
            })
            .collect()
    }

    fn model_stats(
        &self,
        filter_sql: &str,
        params: &[rusqlite::types::Value],
        pricing: &PriceCtx<'_>,
    ) -> Vec<ModelUsageStat> {
        let sql = format!(
            "SELECT model, agent, COALESCE(provider,''), is_local_free, {SELECT_BUCKET_SUMS}
             FROM usage_bucket WHERE {filter_sql}
             GROUP BY model, agent, provider, is_local_free"
        );
        let Ok(mut stmt) = self.conn.prepare(&sql) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(rusqlite::params_from_iter(params.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)? != 0,
                row_sums(r, 4)?,
            ))
        }) else {
            return Vec::new();
        };
        let mut map: BTreeMap<String, (Sums, f64)> = BTreeMap::new();
        let rate_cache = RateCache::new(*pricing, largest_contexts(&self.conn));
        for (model, agent, provider, is_local_free, sums) in rows.flatten() {
            let cost = rate_cache.cost(&agent, &provider, &model, is_local_free, sums.tokens());
            let entry = map
                .entry(if model.trim().is_empty() { "unknown".to_string() } else { model })
                .or_default();
            entry.0.add(
                sums.input as i64,
                sums.output as i64,
                sums.reasoning as i64,
                sums.cache_read as i64,
                sums.cache_write as i64,
            );
            entry.0.calls += sums.calls;
            entry.1 += cost;
        }
        map.into_iter()
            .map(|(model, (sums, cost))| {
                let largest = self.largest_context(&model);
                ModelUsageStat {
                    context_window: pricing::context_window_for(&model, None, largest),
                    model,
                    tokens: sums.tokens(),
                    total_tokens: sums.total(),
                    cost_usd: cost,
                    calls: sums.calls,
                    cache_hit_rate: hit_rate(&sums),
                }
            })
            .collect()
    }

    pub(crate) fn largest_context(&self, model: &str) -> u64 {
        self.conn
            .query_row(
                "SELECT COALESCE(MAX(largest), 0) FROM model_context WHERE model = ?1",
                rusqlite::params![model],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| v.max(0) as u64)
            .unwrap_or(0)
    }
}
