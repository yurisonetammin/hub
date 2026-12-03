use super::statistics_helpers::{
    build_filter, previous_window, query_previous_period, query_session_counts_by_agent,
    query_streak, resolve_window,
};
use super::{
    align_bucket, hit_rate, largest_contexts, row_sums, PriceCtx, RateCache, Sums,
};
use crate::ledger::pricing;
use crate::ledger::store::{UsageStore, BUCKET_MS};
use crate::protocol::{
    AgentUsageDetail, ModelUsageStat, StatisticsBucket, StatisticsQuery, StatisticsResponse,
    StatisticsTotals, UsageBreakdownItem,
};
use chrono::{Local, Utc};
use std::collections::BTreeMap;

/// Bucket rollups expose their call counter as the sixth aggregate column.
const SELECT_BUCKET_SUMS: &str =
    "SUM(input), SUM(output), SUM(reasoning), SUM(cache_read), SUM(cache_write), SUM(calls)";

#[derive(Default)]
struct BucketAcc {
    sums: Sums,
    cost_usd: f64,
    by_agent: BTreeMap<String, u64>,
}

#[derive(Default)]
struct AgentAcc {
    sums: Sums,
    cost_usd: f64,
    cost_cny: f64,
    models: BTreeMap<String, (Sums, f64)>,
}

impl UsageStore {
    // ------------------------------------------------------------- statistics

    /// Range statistics with re-binned buckets for the analytics dashboard.
    /// Reads pre-aggregated 15-minute rollups; only the peak-context probe
    /// touches the raw event table.
    pub fn statistics(&self, query: &StatisticsQuery, pricing: &PriceCtx<'_>) -> StatisticsResponse {
        let now_ms = Utc::now().timestamp_millis();
        let local = Local::now();
        let (from_ms, to_ms, bucket_minutes) = resolve_window(query, now_ms, local);
        let (filter_sql, params) = build_filter(from_ms, to_ms, query, "");
        let param_iter = || rusqlite::params_from_iter(params.iter());

        let rate_cache = RateCache::new(*pricing, largest_contexts(&self.conn));
        let mut buckets: BTreeMap<i64, BucketAcc> = BTreeMap::new();
        let mut agents: BTreeMap<String, AgentAcc> = BTreeMap::new();
        let mut totals = Sums::default();
        let mut totals_cost = 0.0;
        let mut cost_usd_only = 0.0;
        let mut cost_cny_only = 0.0;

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
                    let tokens = sums.tokens();
                    let (cost, usd_only, cny_only) =
                        rate_cache.cost_split(&agent, &provider, &model, is_local_free, tokens);
                    let row_selected = tokens.selected(query.exclude_cache_read);
                    let aligned = align_bucket(b15, bucket_minutes);

                    let b_entry = buckets.entry(aligned).or_default();
                    add_sums(&mut b_entry.sums, &sums);
                    b_entry.cost_usd += cost;
                    if row_selected > 0 {
                        *b_entry.by_agent.entry(agent.clone()).or_insert(0) += row_selected;
                    }

                    let a_entry = agents.entry(agent).or_default();
                    add_sums(&mut a_entry.sums, &sums);
                    a_entry.cost_usd += usd_only;
                    a_entry.cost_cny += cny_only;
                    let model_key = if model.trim().is_empty() {
                        "unknown".to_string()
                    } else {
                        model
                    };
                    let m_entry = a_entry.models.entry(model_key).or_default();
                    add_sums(&mut m_entry.0, &sums);
                    m_entry.1 += cost;

                    add_sums(&mut totals, &sums);
                    totals_cost += cost;
                    cost_usd_only += usd_only;
                    cost_cny_only += cny_only;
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

        let sessions_by_agent = query_session_counts_by_agent(&self.conn, query, from_ms, to_ms);
        let session_count: usize = sessions_by_agent.values().sum();
        let (prev_from, prev_to) = previous_window(query, from_ms, to_ms, local);
        let previous = query_previous_period(&self.conn, query, prev_from, prev_to, &rate_cache);
        let streak = query_streak(&self.conn, query, from_ms, to_ms);

        let by_agent = self.breakdown(&filter_sql, &params, "agent", pricing);
        let by_model = self.breakdown(&filter_sql, &params, "model", pricing);
        let by_project = self.breakdown(&filter_sql, &params, "project", pricing);
        let models = self.model_stats(&filter_sql, &params, pricing);

        let buckets_vec: Vec<StatisticsBucket> = buckets
            .into_iter()
            .map(|(start, acc)| {
                let tokens = acc.sums.tokens();
                StatisticsBucket {
                    bucket_start_ms: start,
                    total_tokens: acc.sums.total(),
                    selected_tokens: tokens.selected(query.exclude_cache_read),
                    tokens,
                    cost_usd: acc.cost_usd,
                    calls: acc.sums.calls,
                    by_agent: acc.by_agent,
                }
            })
            .collect();

        let mut agent_details: Vec<AgentUsageDetail> = agents
            .into_iter()
            .map(|(agent, acc)| {
                let tokens = acc.sums.tokens();
                let selected_tokens = tokens.selected(query.exclude_cache_read);
                let series = buckets_vec
                    .iter()
                    .map(|b| b.by_agent.get(&agent).copied().unwrap_or(0))
                    .collect();
                let mut agent_models: Vec<ModelUsageStat> = acc
                    .models
                    .into_iter()
                    .map(|(model, (sums, cost))| {
                        let largest = self.largest_context(&model);
                        ModelUsageStat {
                            context_window: pricing::context_window_for(&model, None, largest),
                            model, tokens: sums.tokens(), total_tokens: sums.total(),
                            cost_usd: cost, calls: sums.calls, cache_hit_rate: hit_rate(&sums),
                        }
                    })
                    .collect();
                agent_models.sort_by(|a, b| {
                    b.tokens.selected(query.exclude_cache_read)
                        .cmp(&a.tokens.selected(query.exclude_cache_read))
                        .then_with(|| b.total_tokens.cmp(&a.total_tokens))
                        .then_with(|| a.model.cmp(&b.model))
                });
                AgentUsageDetail {
                    session_count: sessions_by_agent.get(&agent).copied().unwrap_or(0),
                    agent, tokens, selected_tokens, cost_usd: acc.cost_usd, cost_cny: acc.cost_cny,
                    calls: acc.sums.calls, models: agent_models, series,
                }
            })
            .collect();
        agent_details.sort_by(|a, b| {
            b.selected_tokens.cmp(&a.selected_tokens)
                .then_with(|| b.tokens.total().cmp(&a.tokens.total()))
                .then_with(|| a.agent.cmp(&b.agent))
        });

        let totals_tokens = totals.tokens();
        StatisticsResponse {
            from_ms, to_ms, bucket_minutes: bucket_minutes as u32,
            buckets: buckets_vec,
            selected_tokens: totals_tokens.selected(query.exclude_cache_read),
            totals: StatisticsTotals {
                tokens: totals_tokens, total_tokens: totals.total(),
                cost_usd: totals_cost, calls: totals.calls, cache_hit_rate: hit_rate(&totals),
            },
            by_agent, by_model, by_project, models, context_used_max,
            previous, session_count, cost_usd_only, cost_cny_only, agent_details, streak,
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
            add_sums(&mut entry.0, &sums);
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

fn add_sums(dst: &mut Sums, src: &Sums) {
    dst.add(
        src.input as i64,
        src.output as i64,
        src.reasoning as i64,
        src.cache_read as i64,
        src.cache_write as i64,
    );
    dst.calls += src.calls;
}
