//! Helper queries and calculations for `UsageStore::statistics`:
//! day-filter windows, previous-period comparison, distinct session counts,
//! and daily activity streak metrics.

use super::{hit_rate, row_sums, RateCache, Sums};
use crate::ledger::store::local_date_str;
use crate::protocol::{ActivityStreak, LedgerRange, StatisticsPrevious, StatisticsQuery};
use chrono::{DateTime, Duration, Local, NaiveDate, TimeZone};
use rusqlite::Connection;
use std::collections::{BTreeMap, HashSet};

const SELECT_BUCKET_SUMS: &str =
    "SUM(input), SUM(output), SUM(reasoning), SUM(cache_read), SUM(cache_write), SUM(calls)";

fn local_midnight_ms(date: NaiveDate, tz: Local) -> Option<i64> {
    let naive = date.and_hms_opt(0, 0, 0)?;
    tz.from_local_datetime(&naive)
        .earliest()
        .or_else(|| tz.from_local_datetime(&naive).latest())
        .map(|dt| dt.timestamp_millis())
}

pub(super) fn parse_day(day: Option<&str>) -> Option<NaiveDate> {
    let raw = day?.trim();
    if raw.is_empty() {
        return None;
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok()
}

/// Resolves `(from_ms, to_ms, bucket_minutes)` for a statistics query.
/// When `query.day` is a valid `YYYY-MM-DD`, narrows to that single local day.
pub(super) fn resolve_window(
    query: &StatisticsQuery,
    now_ms: i64,
    local: DateTime<Local>,
) -> (i64, i64, i64) {
    if let Some(date) = parse_day(query.day.as_deref()) {
        let tz = local.timezone();
        if let Some(from_ms) = local_midnight_ms(date, tz) {
            let next_ms = date
                .succ_opt()
                .and_then(|next| local_midnight_ms(next, tz))
                .unwrap_or(from_ms + 86_400_000);
            let to_ms = (next_ms - 1).max(from_ms);
            let bucket_minutes = (query.bucket_minutes.unwrap_or(60) as i64).clamp(15, 10_080);
            return (from_ms, to_ms, bucket_minutes);
        }
    }
    let (from_ms, to_ms) = query.range.window_ms(now_ms, local);
    let default_bucket = match query.range {
        LedgerRange::Today => 60,
        LedgerRange::Last7d | LedgerRange::Last30d | LedgerRange::Last90d => 1440,
        LedgerRange::Last1y => 10_080,
    };
    let bucket_minutes = (query.bucket_minutes.unwrap_or(default_bucket) as i64).clamp(15, 10_080);
    (from_ms, to_ms, bucket_minutes)
}

/// Resolves the immediately preceding equal-length comparison window.
pub(super) fn previous_window(
    query: &StatisticsQuery,
    from_ms: i64,
    to_ms: i64,
    local: DateTime<Local>,
) -> (i64, i64) {
    if let Some(date) = parse_day(query.day.as_deref()) {
        let tz = local.timezone();
        if let Some(prev_from) = date.pred_opt().and_then(|d| local_midnight_ms(d, tz)) {
            let prev_to = (from_ms - 1).max(prev_from);
            return (prev_from, prev_to);
        }
    }
    let span = (to_ms - from_ms).max(1);
    let prev_to = from_ms - 1;
    let prev_from = prev_to - span;
    (prev_from, prev_to)
}

/// Builds the WHERE clause and bound params for a window and query filters.
pub(super) fn build_filter(
    from_ms: i64,
    to_ms: i64,
    query: &StatisticsQuery,
    alias: &str,
) -> (String, Vec<rusqlite::types::Value>) {
    let col = |name: &str| {
        if alias.is_empty() {
            name.to_string()
        } else {
            format!("{alias}.{name}")
        }
    };
    let mut filter_sql = format!("{} >= ?1 AND {} <= ?2", col("at_ms"), col("at_ms"));
    let mut params: Vec<rusqlite::types::Value> = vec![from_ms.into(), to_ms.into()];
    if let Some(ref agent) = query.agent {
        filter_sql.push_str(&format!(" AND {} = ?{}", col("agent"), params.len() + 1));
        params.push(agent.clone().into());
    }
    if let Some(ref model) = query.model {
        filter_sql.push_str(&format!(" AND {} = ?{}", col("model"), params.len() + 1));
        params.push(model.clone().into());
    }
    if let Some(ref project) = query.project {
        filter_sql.push_str(&format!(" AND {} = ?{}", col("project"), params.len() + 1));
        params.push(project.clone().into());
    }
    (filter_sql, params)
}

/// Distinct root sessions per agent in `[from_ms, to_ms]` (subagents roll up to parent).
pub(super) fn query_session_counts_by_agent(
    conn: &Connection,
    query: &StatisticsQuery,
    from_ms: i64,
    to_ms: i64,
) -> BTreeMap<String, usize> {
    let (filter_sql, params) = build_filter(from_ms, to_ms, query, "b");
    let sql = format!(
        "SELECT b.agent, COUNT(DISTINCT COALESCE(NULLIF(m.parent_id, ''), b.session_id))
         FROM usage_bucket b
         LEFT JOIN session_mapping m ON m.agent = b.agent AND m.session_id = b.session_id
         WHERE b.session_id != '' AND {filter_sql}
         GROUP BY b.agent"
    );
    let mut out = BTreeMap::new();
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return out;
    };
    let Ok(rows) = stmt.query_map(rusqlite::params_from_iter(params.iter()), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?.max(0) as usize))
    }) else {
        return out;
    };
    for (agent, count) in rows.flatten() {
        out.insert(agent, count);
    }
    out
}

/// Aggregated totals for the immediately preceding equal-length period.
pub(super) fn query_previous_period(
    conn: &Connection,
    query: &StatisticsQuery,
    prev_from: i64,
    prev_to: i64,
    rate_cache: &RateCache<'_>,
) -> Option<StatisticsPrevious> {
    let (filter_sql, params) = build_filter(prev_from, prev_to, query, "");
    let sql = format!(
        "SELECT agent, COALESCE(provider,''), model, is_local_free, {SELECT_BUCKET_SUMS}
         FROM usage_bucket WHERE {filter_sql}
         GROUP BY agent, provider, model, is_local_free"
    );
    let mut stmt = conn.prepare(&sql).ok()?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(params.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)? != 0,
                row_sums(r, 4)?,
            ))
        })
        .ok()?;

    let mut totals = Sums::default();
    let mut cost_usd = 0.0;
    let mut cost_cny = 0.0;
    for (agent, provider, model, is_local_free, sums) in rows.flatten() {
        let (_, usd_only, cny_only) =
            rate_cache.cost_split(&agent, &provider, &model, is_local_free, sums.tokens());
        totals.add(
            sums.input as i64,
            sums.output as i64,
            sums.reasoning as i64,
            sums.cache_read as i64,
            sums.cache_write as i64,
        );
        totals.calls += sums.calls;
        cost_usd += usd_only;
        cost_cny += cny_only;
    }

    if totals.calls == 0 && totals.total() == 0 {
        return None;
    }

    let session_count: usize = query_session_counts_by_agent(conn, query, prev_from, prev_to)
        .values()
        .sum();
    let tokens = totals.tokens();
    Some(StatisticsPrevious {
        total_tokens: totals.total(),
        selected_tokens: tokens.selected(query.exclude_cache_read),
        cost_usd,
        cost_cny,
        calls: totals.calls,
        session_count,
        cache_hit_rate: hit_rate(&totals),
    })
}

/// Computes daily activity streak stats for the queried window and filters.
pub(super) fn query_streak(
    conn: &Connection,
    query: &StatisticsQuery,
    from_ms: i64,
    to_ms: i64,
) -> ActivityStreak {
    let (filter_sql, params) = build_filter(from_ms, to_ms, query, "");
    let sql = format!(
        "SELECT date, MIN(at_ms), {SELECT_BUCKET_SUMS}
         FROM usage_bucket WHERE {filter_sql}
         GROUP BY date"
    );
    let mut daily_selected: BTreeMap<String, u64> = BTreeMap::new();
    if let Ok(mut stmt) = conn.prepare(&sql) {
        if let Ok(rows) = stmt.query_map(rusqlite::params_from_iter(params.iter()), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, row_sums(r, 2)?))
        }) {
            for (date, at_ms, sums) in rows.flatten() {
                let day = if date.trim().is_empty() {
                    local_date_str(at_ms)
                } else {
                    date
                };
                let selected = sums.tokens().selected(query.exclude_cache_read);
                if selected > 0 {
                    *daily_selected.entry(day).or_insert(0) += selected;
                }
            }
        }
    }
    let end_date = Local
        .timestamp_millis_opt(to_ms)
        .single()
        .unwrap_or_else(Local::now)
        .date_naive();
    compute_streak(&daily_selected, end_date)
}

pub(super) fn compute_streak(
    daily_selected: &BTreeMap<String, u64>,
    end_date: NaiveDate,
) -> ActivityStreak {
    let mut active: Vec<(NaiveDate, String, u64)> = daily_selected
        .iter()
        .filter(|(_, &tokens)| tokens > 0)
        .filter_map(|(key, &tokens)| {
            NaiveDate::parse_from_str(key, "%Y-%m-%d")
                .ok()
                .map(|d| (d, key.clone(), tokens))
        })
        .collect();
    if active.is_empty() {
        return ActivityStreak::default();
    }
    active.sort_by_key(|(d, _, _)| *d);

    let active_days = active.len() as u32;
    let first_date = Some(active[0].1.clone());
    let span_end = end_date.max(active.last().unwrap().0);
    let span_days = ((span_end - active[0].0).num_days().max(0) + 1) as u32;
    let total_tokens: u64 = active.iter().map(|(_, _, t)| *t).sum();
    let avg_active_day_tokens = total_tokens / active.len() as u64;

    let mut peak_day_date: Option<String> = None;
    let mut peak_day_tokens = 0u64;
    for (_, key, tokens) in &active {
        if *tokens >= peak_day_tokens {
            peak_day_tokens = *tokens;
            peak_day_date = Some(key.clone());
        }
    }

    let mut longest = 0u32;
    let mut run = 0u32;
    let mut prev: Option<NaiveDate> = None;
    for (date, _, _) in &active {
        if prev.is_some_and(|p| *date == p + Duration::days(1)) {
            run += 1;
        } else {
            run = 1;
        }
        longest = longest.max(run);
        prev = Some(*date);
    }

    let active_set: HashSet<NaiveDate> = active.iter().map(|(d, _, _)| *d).collect();
    let mut cursor = if active_set.contains(&end_date) {
        Some(end_date)
    } else {
        end_date
            .pred_opt()
            .filter(|yesterday| active_set.contains(yesterday))
    };
    let mut current = 0u32;
    while let Some(day) = cursor {
        if active_set.contains(&day) {
            current += 1;
            cursor = day.pred_opt();
        } else {
            break;
        }
    }

    ActivityStreak {
        active_days,
        span_days,
        first_date,
        avg_active_day_tokens,
        peak_day_date,
        peak_day_tokens,
        current_streak_days: current,
        longest_streak_days: longest,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::store::{EventRow, UsageStore};
    use crate::ledger::analytics::PriceCtx;
    use crate::protocol::{AgentKind, CustomPrice, PriceCurrency, PriceRegion, TokenBreakdown};

    fn make_event(
        agent: AgentKind,
        session_id: &str,
        key: &str,
        at_ms: i64,
        model: &str,
        input: u64,
        output: u64,
        cache_read: u64,
    ) -> EventRow {
        EventRow {
            agent,
            session_id: session_id.into(),
            event_key: key.into(),
            timestamp_ms: at_ms,
            project: "proj".into(),
            model: model.into(),
            provider: None,
            is_local_free: false,
            tokens: TokenBreakdown {
                input,
                output,
                reasoning: 0,
                cache_read,
                cache_write: 0,
            },
            duration_ms: None,
            context_window: None,
            compacted: false,
            tools: Vec::new(),
        }
    }

    #[test]
    fn statistics_extended_fields_cover_exclude_cache_previous_day_streak_and_dual_currency() {
        let store = UsageStore::open_in_memory().unwrap();
        let local = Local::now();
        let today = local.date_naive();
        let tz = local.timezone();
        let at_day_offset = |days_ago: i64, hour: u32| -> i64 {
            let d = today - Duration::days(days_ago);
            tz.from_local_datetime(&d.and_hms_opt(hour, 15, 0).unwrap())
                .earliest()
                .unwrap()
                .timestamp_millis()
        };

        let today_mid = local_midnight_ms(today, tz).unwrap();
        let now_ms = local.timestamp_millis();
        let (today_t1, today_t2) = if now_ms >= today_mid + 60_000 {
            (now_ms - 60_000, now_ms - 30_000)
        } else {
            (today_mid, (today_mid + 1_000).min(now_ms))
        };

        // Current 7d window: today (claude + deepseek), yesterday (claude), 2 days ago (codex).
        // Previous 7d window: 9 days ago (claude).
        store.write_events(&[
            make_event(AgentKind::ClaudeCode, "s-today-1", "k1", today_t1, "claude-sonnet-4-5", 100_000, 20_000, 500_000),
            make_event(AgentKind::DeepSeek, "s-today-2", "k2", today_t2, "deepseek-v4-pro", 1_000_000, 0, 0),
            make_event(AgentKind::ClaudeCode, "s-yest", "k3", at_day_offset(1, 10), "claude-sonnet-4-5", 50_000, 10_000, 100_000),
            make_event(AgentKind::Codex, "s-2d", "k4", at_day_offset(2, 10), "gpt-5.4", 40_000, 10_000, 0),
            make_event(AgentKind::ClaudeCode, "s-prev", "k5", at_day_offset(9, 10), "claude-sonnet-4-5", 80_000, 20_000, 200_000),
        ]);

        let custom: BTreeMap<String, CustomPrice> = BTreeMap::new();
        let mult: BTreeMap<String, f64> = BTreeMap::new();
        let pricing = PriceCtx {
            custom_prices: &custom,
            relay_multipliers: &mult,
            relays: None,
            region: PriceRegion::China,
            fx_cny_per_usd: 7.2,
        };

        let q = StatisticsQuery {
            range: LedgerRange::Last7d,
            exclude_cache_read: true,
            ..Default::default()
        };
        let resp = store.statistics(&q, &pricing);

        // Totals & exclude_cache_read
        assert_eq!(resp.totals.total_tokens, 1_830_000);
        assert_eq!(resp.selected_tokens, 1_230_000);
        assert_eq!(resp.session_count, 4);

        // Dual currency: Claude/GPT billed in USD, DeepSeek in China region billed in CNY
        assert!(resp.cost_usd_only > 0.0);
        assert!(resp.cost_cny_only > 0.0);
        let expected_unified = resp.cost_usd_only + resp.cost_cny_only / 7.2;
        assert!((resp.totals.cost_usd - expected_unified).abs() < 1e-9);

        // Buckets have by_agent and selected_tokens; agent_details series align with buckets.len()
        let bucket_selected_sum: u64 = resp.buckets.iter().map(|b| b.selected_tokens).sum();
        assert_eq!(bucket_selected_sum, resp.selected_tokens);
        assert_eq!(resp.agent_details.len(), 3);
        for detail in &resp.agent_details {
            assert_eq!(detail.series.len(), resp.buckets.len());
            assert_eq!(detail.series.iter().sum::<u64>(), detail.selected_tokens);
            assert!(!detail.models.is_empty());
        }
        let ds = resp.agent_details.iter().find(|a| a.agent == "deepseek").unwrap();
        assert_eq!(ds.cost_usd, 0.0);
        assert!(ds.cost_cny > 0.0);
        assert_eq!(ds.session_count, 1);

        // Previous period comparison (9 days ago falls inside previous 7d window)
        let prev = resp.previous.as_ref().expect("previous period should be populated");
        assert_eq!(prev.total_tokens, 300_000);
        assert_eq!(prev.selected_tokens, 100_000);
        assert_eq!(prev.session_count, 1);
        assert_eq!(prev.calls, 1);
        assert!(prev.cost_usd > 0.0);

        // Streak across today, yesterday, 2 days ago
        assert_eq!(resp.streak.active_days, 3);
        assert_eq!(resp.streak.span_days, 3);
        assert_eq!(resp.streak.current_streak_days, 3);
        assert_eq!(resp.streak.longest_streak_days, 3);
        assert_eq!(resp.streak.peak_day_tokens, 1_120_000);
        assert_eq!(resp.streak.first_date.as_deref(), Some((today - Duration::days(2)).format("%Y-%m-%d").to_string().as_str()));

        // Day filter narrows strictly to yesterday (and previous compares against 2 days ago)
        let yest_str = (today - Duration::days(1)).format("%Y-%m-%d").to_string();
        let day_resp = store.statistics(
            &StatisticsQuery {
                day: Some(yest_str),
                exclude_cache_read: false,
                ..Default::default()
            },
            &pricing,
        );
        assert_eq!(day_resp.bucket_minutes, 60);
        assert_eq!(day_resp.totals.total_tokens, 160_000);
        assert_eq!(day_resp.selected_tokens, 160_000);
        assert_eq!(day_resp.session_count, 1);
        let day_prev = day_resp.previous.as_ref().expect("day before yesterday has codex usage");
        assert_eq!(day_prev.total_tokens, 50_000);

        // Custom CNY price splits into cost_cny_only even in International region.
        let mut custom_cny = BTreeMap::new();
        custom_cny.insert(
            "deepseek-v4-pro".to_string(),
            CustomPrice {
                currency: PriceCurrency::Cny,
                input: 10.0,
                output: 20.0,
                cache_read: 1.0,
                cache_write: 10.0,
            },
        );
        let intl_pricing = PriceCtx {
            custom_prices: &custom_cny,
            relay_multipliers: &mult,
            relays: None,
            region: PriceRegion::International,
            fx_cny_per_usd: 7.2,
        };
        let intl_resp = store.statistics(&q, &intl_pricing);
        assert!((intl_resp.cost_cny_only - 10.0).abs() < 1e-9);
        assert!(intl_resp.cost_usd_only > 0.0);
    }

    #[test]
    fn streak_counts_yesterday_when_today_is_empty() {
        let mut daily = BTreeMap::new();
        daily.insert("2026-11-28".into(), 1_000);
        daily.insert("2026-11-29".into(), 5_000);
        daily.insert("2026-11-30".into(), 2_000);
        let end = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let s = compute_streak(&daily, end);
        assert_eq!(s.active_days, 3);
        assert_eq!(s.span_days, 4);
        assert_eq!(s.first_date.as_deref(), Some("2026-11-28"));
        assert_eq!(s.peak_day_date.as_deref(), Some("2026-11-29"));
        assert_eq!(s.peak_day_tokens, 5_000);
        assert_eq!(s.avg_active_day_tokens, 2_666);
        assert_eq!(s.current_streak_days, 3);
        assert_eq!(s.longest_streak_days, 3);
    }
}
