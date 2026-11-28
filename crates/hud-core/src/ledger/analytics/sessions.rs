use super::{
    hit_rate, row_sums, turn_index, PriceCtx, Sums, SELECT_SUMS,
};
use crate::agents::types::UsageMark;
use crate::ledger::pricing;
use crate::ledger::store::{bucket_start, EventRow, MarkRow, UsageStore};
use crate::protocol::{
    AgentKind, SessionUsageDetail,
    SessionUsageRef, StatisticsTotals,
    TokenBreakdown, TurnCall, TurnInfo,
};
use chrono::Utc;
use std::str::FromStr;

impl UsageStore {
    // ---------------------------------------------------------- session views

    /// Top sessions by total tokens within the last 30 days.
    pub fn session_refs(&self, limit: usize, pricing: &PriceCtx<'_>) -> Vec<SessionUsageRef> {
        let since_ms = Utc::now().timestamp_millis() - 30 * 86_400_000;
        let sql = format!(
            "SELECT e.agent, e.session_id, COALESCE(sm.parent_id, ''), e.project, e.model,
                    COALESCE(e.provider,''), {SELECT_SUMS}, MIN(e.at_ms), MAX(e.at_ms)
             FROM usage_event e
             LEFT JOIN session_mapping sm ON sm.agent = e.agent AND sm.session_id = e.session_id
             WHERE e.at_ms >= ?1
             GROUP BY e.agent, e.session_id, e.provider, e.model
             ORDER BY SUM(e.input + e.output + e.reasoning + e.cache_read + e.cache_write) DESC
             LIMIT {limit}"
        );
        let Ok(mut stmt) = self.conn.prepare(&sql) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(rusqlite::params![since_ms], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                row_sums(r, 6)?,
                r.get::<_, i64>(12)?,
                r.get::<_, i64>(13)?,
            ))
        }) else {
            return Vec::new();
        };
        let mut refs: Vec<SessionUsageRef> = Vec::new();
        for (agent, session_id, parent, project, model, provider, sums, first, last) in rows.flatten() {
            let Ok(agent) = AgentKind::from_str(&agent) else { continue };
            let cost = pricing.cost(agent, &provider, &model, false, &sums.tokens());
            if let Some(existing) = refs
                .iter_mut()
                .find(|r| r.session_id == session_id && r.agent == agent)
            {
                existing.tokens.input += sums.input;
                existing.tokens.output += sums.output;
                existing.tokens.reasoning += sums.reasoning;
                existing.tokens.cache_read += sums.cache_read;
                existing.tokens.cache_write += sums.cache_write;
                existing.total_tokens += sums.total();
                existing.cost_usd += cost;
                existing.calls += sums.calls;
                existing.first_at_ms = existing.first_at_ms.min(first);
                existing.last_at_ms = existing.last_at_ms.max(last);
            } else {
                refs.push(SessionUsageRef {
                    agent,
                    parent_session_id: if parent.is_empty() { None } else { Some(parent) },
                    session_id: session_id.clone(),
                    project: if project.trim().is_empty() { "未知项目".into() } else { project },
                    model,
                    tokens: sums.tokens(),
                    total_tokens: sums.total(),
                    cost_usd: cost,
                    calls: sums.calls,
                    first_at_ms: first,
                    last_at_ms: last,
                    cache_hit_rate: hit_rate(&sums),
                });
            }
        }
        refs.sort_by(|a, b| {
            b.total_tokens
                .cmp(&a.total_tokens)
                .then_with(|| b.last_at_ms.cmp(&a.last_at_ms))
        });
        refs
    }

    /// Per-session turn breakdown: calls folded into turns delimited by prompt
    /// marks (or 15-minute periods when the agent exposes no prompt marks).
    pub fn session_detail(
        &self,
        agent: AgentKind,
        session_id: &str,
        pricing: &PriceCtx<'_>,
    ) -> Option<SessionUsageDetail> {
        let rows = self.session_event_rows(agent, session_id)?;
        if rows.is_empty() {
            return None;
        }
        let marks = self.session_marks(agent, session_id);

        let mut prompts: Vec<i64> = marks
            .iter()
            .filter(|m| m.kind == UsageMark::PROMPT)
            .map(|m| m.at_ms)
            .collect();
        let compactions: Vec<i64> = marks
            .iter()
            .filter(|m| m.kind == UsageMark::COMPACTION)
            .map(|m| m.at_ms)
            .collect();
        prompts.sort_unstable();
        prompts.dedup();

        let by_prompt = !prompts.is_empty();
        let turns_by = if by_prompt { "prompt" } else { "period" };

        let mut turn_bounds: Vec<(i64, String)> = Vec::new();
        if by_prompt {
            for start in &prompts {
                turn_bounds.push((*start, format!("t{start}")));
            }
        } else {
            for row in &rows {
                let b = bucket_start(row.timestamp_ms);
                if turn_bounds.last().map(|(s, _)| *s) != Some(b) {
                    turn_bounds.push((b, format!("p{b}")));
                }
            }
        }

        let mut turns: Vec<TurnInfo> = Vec::new();
        let mut totals = Sums::default();
        let mut totals_cost = 0.0;

        for row in &rows {
            let idx = turn_index(&turn_bounds, row.timestamp_ms);
            while turns.len() <= idx {
                let (start, id) = turn_bounds
                    .get(turns.len())
                    .cloned()
                    .unwrap_or((row.timestamp_ms, format!("t{}", row.timestamp_ms)));
                turns.push(TurnInfo {
                    id,
                    start_ms: start,
                    end_ms: start,
                    tokens: TokenBreakdown::default(),
                    total_tokens: 0,
                    cost_usd: 0.0,
                    calls: 0,
                    context_used: 0,
                    context_window: 0,
                    context_pct: 0.0,
                    compacted: false,
                    cache_hit_rate: 0.0,
                    calls_detail: Vec::new(),
                });
            }
            let turn = &mut turns[idx];
            let tokens = row.tokens;
            let provider_str = row.provider.as_deref().unwrap_or("");
            let cost = pricing.cost(agent, provider_str, &row.model, row.is_local_free, &tokens);
            turn.end_ms = turn.end_ms.max(row.timestamp_ms);
            turn.tokens.input += tokens.input;
            turn.tokens.output += tokens.output;
            turn.tokens.reasoning += tokens.reasoning;
            turn.tokens.cache_read += tokens.cache_read;
            turn.tokens.cache_write += tokens.cache_write;
            turn.total_tokens += tokens.total();
            turn.cost_usd += cost;
            turn.calls += 1;
            turn.context_used = tokens.prompt(); // latest call wins
            if let Some(w) = row.context_window {
                turn.context_window = turn.context_window.max(w);
            }
            turn.calls_detail.push(TurnCall {
                at_ms: row.timestamp_ms,
                model: row.model.clone(),
                tokens,
                total_tokens: row.tokens.total(),
                cost_usd: cost,
                duration_ms: row.duration_ms,
                tools: row.tools.clone(),
                context_used: row.tokens.prompt(),
                context_window: row.context_window,
                provider: row.provider.clone().filter(|p| !p.is_empty()),
            });
            totals.add(
                row.tokens.input as i64,
                row.tokens.output as i64,
                row.tokens.reasoning as i64,
                row.tokens.cache_read as i64,
                row.tokens.cache_write as i64,
            );
            totals.calls += 1;
            totals_cost += cost;
        }

        // Attach compaction marks + context windows + hit rates per turn.
        let session_model = rows.last().map(|r| r.model.clone()).unwrap_or_default();
        let reported_session = rows.iter().filter_map(|r| r.context_window).max();
        let largest_session = self.largest_context(&session_model);
        let session_window = pricing::context_window_for(&session_model, reported_session, largest_session);
        for turn in &mut turns {
            if compactions.iter().any(|at| *at >= turn.start_ms && *at <= turn.end_ms) {
                turn.compacted = true;
            }
            if turn.context_window == 0 {
                let model = turn
                    .calls_detail
                    .last()
                    .map(|c| c.model.clone())
                    .unwrap_or_else(|| session_model.clone());
                let turn_largest = self.largest_context(&model);
                turn.context_window = pricing::context_window_for(&model, None, turn_largest);
            }
            if turn.context_window == 0 {
                turn.context_window = session_window;
            }
            turn.context_pct = if turn.context_window > 0 {
                (turn.context_used as f64 / turn.context_window as f64).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut tsum = Sums::default();
            for c in &turn.calls_detail {
                tsum.add(
                    c.tokens.input as i64,
                    c.tokens.output as i64,
                    c.tokens.reasoning as i64,
                    c.tokens.cache_read as i64,
                    c.tokens.cache_write as i64,
                );
            }
            turn.cache_hit_rate = hit_rate(&tsum);
        }

        let first = rows.first().map(|r| r.timestamp_ms).unwrap_or(0);
        let last = rows.last().map(|r| r.timestamp_ms).unwrap_or(0);
        let project = rows
            .iter()
            .map(|r| r.project.clone())
            .find(|p| !p.trim().is_empty())
            .unwrap_or_default();
        Some(SessionUsageDetail {
            agent,
            session_id: session_id.to_string(),
            project: if project.trim().is_empty() { "未知项目".into() } else { project },
            model: session_model,
            first_at_ms: first,
            last_at_ms: last,
            totals: StatisticsTotals {
                tokens: totals.tokens(),
                total_tokens: totals.total(),
                cost_usd: totals_cost,
                calls: totals.calls,
                cache_hit_rate: hit_rate(&totals),
            },
            context_window: session_window,
            turns_by,
            turns,
        })
    }

    fn session_event_rows(&self, agent: AgentKind, session_id: &str) -> Option<Vec<EventRow>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT at_ms, project, model, COALESCE(provider,''), is_local_free,
                        input, output, reasoning, cache_read, cache_write,
                        duration_ms, context_window, compacted, tools
                 FROM usage_event WHERE agent = ?1 AND session_id = ?2 ORDER BY at_ms ASC",
            )
            .ok()?;
        let rows = stmt
            .query_map(rusqlite::params![agent.cli_arg(), session_id], |r| {
                Ok(EventRow {
                    agent,
                    session_id: session_id.to_string(),
                    event_key: String::new(),
                    timestamp_ms: r.get(0)?,
                    project: r.get(1)?,
                    model: r.get(2)?,
                    provider: Some(r.get::<_, String>(3)?),
                    is_local_free: r.get::<_, i64>(4)? != 0,
                    tokens: TokenBreakdown {
                        input: r.get::<_, i64>(5)?.max(0) as u64,
                        output: r.get::<_, i64>(6)?.max(0) as u64,
                        reasoning: r.get::<_, i64>(7)?.max(0) as u64,
                        cache_read: r.get::<_, i64>(8)?.max(0) as u64,
                        cache_write: r.get::<_, i64>(9)?.max(0) as u64,
                    },
                    duration_ms: r.get::<_, Option<i64>>(10)?.map(|v| v.max(0) as u64),
                    context_window: r.get::<_, Option<i64>>(11)?.map(|v| v.max(0) as u64),
                    compacted: r.get::<_, i64>(12)? != 0,
                    tools: serde_json::from_str(&r.get::<_, String>(13)?).unwrap_or_default(),
                })
            })
            .ok()?;
        Some(rows.flatten().collect())
    }

    fn session_marks(&self, agent: AgentKind, session_id: &str) -> Vec<MarkRow> {
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT at_ms, kind FROM usage_mark WHERE agent = ?1 AND session_id = ?2 ORDER BY at_ms ASC",
        ) else {
            return Vec::new();
        };
        let rows = stmt.query_map(rusqlite::params![agent.cli_arg(), session_id], |r| {
            Ok(MarkRow {
                agent,
                session_id: session_id.to_string(),
                at_ms: r.get(0)?,
                kind: r.get::<_, i64>(1)?.max(0) as u8,
            })
        });
        match rows {
            Ok(rows) => rows.flatten().collect(),
            Err(_) => Vec::new(),
        }
    }
}
