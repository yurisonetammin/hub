//! Per-window reply throughput (`Gauge`) and token consumption (`Sigma`) queries
//! over the SQLite `usage_event` table, matching upstream `agenthub` metering semantics.
use crate::ledger::store::UsageStore;
use crate::protocol::AgentKind;

const HOUR_MS: i64 = 3_600_000;
const WEEK_MS: i64 = 7 * 24 * HOUR_MS;
const REPLY_RATE_CALLS: u64 = 3;
const REPLY_RATE_SPAN_MS: u64 = 5_000;

#[derive(Debug, Clone, PartialEq)]
pub struct LedgerReplyRate {
    pub tokens_per_second: f64,
    pub calls: u64,
    pub tokens_out: u64,
    pub lower_bound: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LedgerConsumed {
    pub total_tokens: u64,
    pub calls: u64,
    pub tokens_per_hour: Option<f64>,
    pub observed_from_ms: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LedgerWindowMetrics {
    pub reply_rate: Option<LedgerReplyRate>,
    pub consumed: Option<LedgerConsumed>,
}

/// Evaluates whether a single LLM call counts toward reply rate (exact upstream rule):
/// - `duration_ms` present: timed by log, span in `100..=600_000` ms.
/// - `duration_ms` absent: timed by inter-call gap within same session, `100..=120_000` ms.
/// - Requires `tokens >= 10` and `tokens <= span_ms * 10` (<= 10,000 tok/s sanity cap).
pub(crate) fn reply_span(
    tokens: u64,
    duration_ms: Option<i64>,
    gap_ms: Option<i64>,
) -> Option<(u64, bool)> {
    let (span, timed, cap) = match duration_ms {
        Some(duration) => (duration, true, 600_000),
        None => (gap_ms?, false, 120_000),
    };
    let span = u64::try_from(span)
        .ok()
        .filter(|s| (100..=cap).contains(s))?;
    (tokens >= 10 && tokens <= span.saturating_mul(10)).then_some((span, timed))
}

/// Computes reply rate from `[gap_timed, log_timed]` tuples of `(output_tokens, span_ms, calls)`.
/// Prefers log-timed calls when sufficient (`>= 3` calls and `>= 5s` total); otherwise falls back
/// to gap-timed calls marked `lower_bound = true`.
pub(crate) fn compute_reply_rate(sums: [(u64, u64, u64); 2]) -> Option<LedgerReplyRate> {
    let enough =
        |(_, span, calls): (u64, u64, u64)| calls >= REPLY_RATE_CALLS && span >= REPLY_RATE_SPAN_MS;
    let (lower_bound, (tokens_out, span_ms, calls)) = if enough(sums[1]) {
        (false, sums[1])
    } else if enough(sums[0]) {
        (true, sums[0])
    } else {
        return None;
    };
    Some(LedgerReplyRate {
        tokens_per_second: tokens_out as f64 / (span_ms as f64 / 1000.0),
        calls,
        tokens_out,
        lower_bound,
    })
}

pub(crate) fn model_matches_scope(model: &str, scope: &str) -> bool {
    let lower = model.to_ascii_lowercase();
    match scope {
        "claude" => {
            lower.contains("claude")
                || lower.contains("sonnet")
                || lower.contains("opus")
                || lower.contains("haiku")
        }
        other => lower.contains(other),
    }
}

impl UsageStore {
    /// Computes per-window `reply_rate` and `consumed` for one agent (+ optional model family scope).
    pub fn window_usage_metrics(
        &self,
        agent: AgentKind,
        model_scope: Option<&str>,
        window_start_ms: Option<i64>,
        now_ms: i64,
    ) -> LedgerWindowMetrics {
        let reply_rate = self.query_reply_rate(agent, model_scope, window_start_ms, now_ms);
        let consumed = window_start_ms
            .filter(|&start| start < now_ms)
            .and_then(|start| self.query_window_consumed(agent, model_scope, start, now_ms));
        LedgerWindowMetrics {
            reply_rate,
            consumed,
        }
    }

    fn query_reply_rate(
        &self,
        agent: AgentKind,
        model_scope: Option<&str>,
        window_start_ms: Option<i64>,
        now_ms: i64,
    ) -> Option<LedgerReplyRate> {
        let week_from = now_ms.saturating_sub(WEEK_MS);
        let hour_from = now_ms.saturating_sub(HOUR_MS);
        let active_start = window_start_ms.filter(|&s| s < now_ms);
        let search_from = active_start.map_or(week_from, |s| s.min(week_from));

        let sql = "WITH ordered AS (
                SELECT model, at_ms, (output + reasoning) AS out_tok, duration_ms,
                       at_ms - LAG(at_ms) OVER (PARTITION BY session_id ORDER BY at_ms, event_key) AS gap_ms
                FROM usage_event
                WHERE agent = ?1 AND at_ms >= ?2 AND at_ms <= ?3
            )
            SELECT model, at_ms, out_tok, duration_ms, gap_ms
            FROM ordered
            WHERE out_tok >= 10
              AND ((duration_ms BETWEEN 100 AND 600000)
                   OR (duration_ms IS NULL AND gap_ms BETWEEN 100 AND 120000))";

        let Ok(mut stmt) = self.conn.prepare(sql) else {
            return None;
        };
        let Ok(rows) = stmt.query_map(
            rusqlite::params![agent.cli_arg(), search_from, now_ms],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?.max(0) as u64,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                ))
            },
        ) else {
            return None;
        };

        let mut win_sums = [(0u64, 0u64, 0u64); 2];
        let mut hour_sums = [(0u64, 0u64, 0u64); 2];
        let mut week_sums = [(0u64, 0u64, 0u64); 2];

        for (model, at_ms, out_tok, duration_ms, gap_ms) in rows.flatten() {
            if let Some(scope) = model_scope {
                if !model_matches_scope(&model, scope) {
                    continue;
                }
            }
            let Some((span, timed)) = reply_span(out_tok, duration_ms, gap_ms) else {
                continue;
            };
            let idx = usize::from(timed);
            if let Some(start) = active_start {
                if at_ms >= start {
                    win_sums[idx].0 += out_tok;
                    win_sums[idx].1 += span;
                    win_sums[idx].2 += 1;
                }
            }
            if at_ms >= hour_from {
                hour_sums[idx].0 += out_tok;
                hour_sums[idx].1 += span;
                hour_sums[idx].2 += 1;
            }
            if at_ms >= week_from {
                week_sums[idx].0 += out_tok;
                week_sums[idx].1 += span;
                week_sums[idx].2 += 1;
            }
        }

        // Prefer the active quota window span when populated; fall back to latest
        // 1h and then 7d (matching upstream agenthub's fallback when a cycle just reset).
        if active_start.is_some() {
            if let Some(rate) = compute_reply_rate(win_sums) {
                return Some(rate);
            }
        }
        compute_reply_rate(hour_sums).or_else(|| compute_reply_rate(week_sums))
    }

    fn query_window_consumed(
        &self,
        agent: AgentKind,
        model_scope: Option<&str>,
        window_start_ms: i64,
        now_ms: i64,
    ) -> Option<LedgerConsumed> {
        let oldest_ms: Option<i64> = self
            .conn
            .query_row(
                "SELECT MIN(at_ms) FROM usage_event WHERE agent = ?1",
                rusqlite::params![agent.cli_arg()],
                |r| r.get(0),
            )
            .ok()
            .flatten();
        let oldest_ms = oldest_ms?;

        let sql = "SELECT model, SUM(input), SUM(output), SUM(reasoning),
                          SUM(cache_read), SUM(cache_write), COUNT(*)
                   FROM usage_event
                   WHERE agent = ?1 AND at_ms >= ?2 AND at_ms <= ?3
                   GROUP BY model";
        let Ok(mut stmt) = self.conn.prepare(sql) else {
            return None;
        };
        let Ok(rows) = stmt.query_map(
            rusqlite::params![agent.cli_arg(), window_start_ms, now_ms],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?.max(0) as u64,
                    r.get::<_, i64>(2)?.max(0) as u64,
                    r.get::<_, i64>(3)?.max(0) as u64,
                    r.get::<_, i64>(4)?.max(0) as u64,
                    r.get::<_, i64>(5)?.max(0) as u64,
                    r.get::<_, i64>(6)?.max(0) as u64,
                ))
            },
        ) else {
            return None;
        };

        let mut total_tokens = 0u64;
        let mut active_tokens = 0u64;
        let mut calls = 0u64;
        for (model, input, output, reasoning, cache_read, cache_write, cnt) in rows.flatten() {
            if let Some(scope) = model_scope {
                if !model_matches_scope(&model, scope) {
                    continue;
                }
            }
            total_tokens += input + output + reasoning + cache_read + cache_write;
            active_tokens += input + output + reasoning + cache_write;
            calls += cnt;
        }

        let observed_from = window_start_ms.max(oldest_ms);
        let hours = (now_ms - observed_from) as f64 / HOUR_MS as f64;
        if hours <= 0.0 && total_tokens == 0 {
            return None;
        }
        let tokens_per_hour = (hours > 0.0 && active_tokens > 0)
            .then(|| (active_tokens as f64 / hours).round());
        Some(LedgerConsumed {
            total_tokens,
            calls,
            tokens_per_hour,
            observed_from_ms: Some(observed_from),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::store::EventRow;
    use crate::protocol::TokenBreakdown;

    fn evt(key: &str, session: &str, at_ms: i64, model: &str, out: u64, dur: Option<u64>) -> EventRow {
        EventRow {
            agent: AgentKind::Codex,
            session_id: session.into(),
            event_key: key.into(),
            timestamp_ms: at_ms,
            project: "proj".into(),
            model: model.into(),
            provider: Some("openai".into()),
            is_local_free: false,
            tokens: TokenBreakdown {
                input: 1_000,
                output: out,
                reasoning: 0,
                cache_read: 500,
                cache_write: 0,
            },
            duration_ms: dur,
            context_window: None,
            compacted: false,
            tools: Vec::new(),
        }
    }

    #[test]
    fn reply_rate_prefers_log_timed_and_falls_back_to_gap_floor() {
        assert!(compute_reply_rate([(0, 0, 0), (300, 4_999, 3)]).is_none());
        let timed = compute_reply_rate([(400, 20_000, 3), (600, 6_000, 3)]).unwrap();
        assert!(!timed.lower_bound);
        assert!((timed.tokens_per_second - 100.0).abs() < 1e-6);

        let floor = compute_reply_rate([(400, 20_000, 3), (300, 3_000, 2)]).unwrap();
        assert!(floor.lower_bound);
        assert!((floor.tokens_per_second - 20.0).abs() < 1e-6);
    }

    #[test]
    fn consumed_separates_5h_and_7d_windows_and_computes_gap_reply_rate() {
        let store = UsageStore::open_in_memory().unwrap();
        let now = 1_700_000_000_000i64;
        let five_h_start = now - 5 * HOUR_MS;
        let week_start = now - WEEK_MS;
        // One older event inside 7d but outside 5h, plus 4 recent gap-timed events inside 5h.
        store.write_events(&[
            evt("old", "s1", now - 24 * HOUR_MS, "gpt-5.4", 500, Some(5_000)),
            evt("e0", "s2", now - 60_000, "gpt-5.4", 100, None),
            evt("e1", "s2", now - 50_000, "gpt-5.4", 200, None),
            evt("e2", "s2", now - 40_000, "gpt-5.4", 200, None),
            evt("e3", "s2", now - 30_000, "gpt-5.4", 200, None),
        ]);

        let m5 = store.window_usage_metrics(AgentKind::Codex, None, Some(five_h_start), now);
        let m7 = store.window_usage_metrics(AgentKind::Codex, None, Some(week_start), now);
        let c5 = m5.consumed.expect("5h consumed");
        let c7 = m7.consumed.expect("7d consumed");
        assert_eq!(c5.calls, 4);
        assert_eq!(c7.calls, 5);
        assert!(c7.total_tokens > c5.total_tokens);

        let rr = m5.reply_rate.expect("gap reply rate");
        assert!(rr.lower_bound);
        assert_eq!(rr.calls, 3);
        assert_eq!(rr.tokens_out, 600);
        assert!((rr.tokens_per_second - 20.0).abs() < 1e-6);
    }
}
