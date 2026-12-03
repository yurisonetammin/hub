use super::{
    hit_rate, largest_contexts, row_sums, turn_index, PriceCtx, Sums,
};
/// Bucket rollups: calls counter instead of COUNT(*).
const SELECT_BUCKET_SUMS: &str =
    "SUM(input), SUM(output), SUM(reasoning), SUM(cache_read), SUM(cache_write), SUM(calls)";
use crate::agents::types::UsageMark;
use crate::ledger::pricing;
use crate::ledger::store::{bucket_start, UsageStore};
use crate::protocol::{
    AgentKind, SessionUsageDetail,
    SessionUsageRef, StatisticsTotals,
    TokenBreakdown, TurnCall, TurnInfo,
};
mod enrich;
mod rows;

use chrono::Utc;
use std::str::FromStr;

impl UsageStore {
    // ---------------------------------------------------------- session views

    /// Top sessions within the last 90 days (bucket rollups joined with `session_mapping`).
    pub fn session_refs(&self, limit: usize, pricing: &PriceCtx<'_>, client: Option<&crate::clients::ClientDef>) -> Vec<SessionUsageRef> {
        let days = if client.is_some() { 30 } else { 90 };
        let since_ms = Utc::now().timestamp_millis() - days * 86_400_000;
        let agent_filter = client.map(|client| client.agent.cli_arg());
        let sql_limit = if client.is_some() { -1 } else { (limit.saturating_mul(4)).max(600) as i64 };
        let sql = format!(
            "SELECT e.agent, e.session_id, COALESCE(sm.parent_id, ''), e.project, e.model,
                    COALESCE(e.provider,''), e.is_local_free, {SELECT_BUCKET_SUMS}, MIN(e.at_ms), MAX(e.at_ms),
                    COALESCE(sm.title, ''), COALESCE(sm.cwd, ''), COALESCE(sm.client_surface, '')
             FROM usage_bucket e
             LEFT JOIN session_mapping sm ON sm.agent = e.agent AND sm.session_id = e.session_id
             WHERE e.at_ms >= ?1 AND (?3 IS NULL OR e.agent = ?3)
             GROUP BY e.agent, e.session_id, e.provider, e.model, e.is_local_free
             ORDER BY MAX(e.at_ms) DESC
             LIMIT ?2"
        );
        let Ok(mut stmt) = self.conn.prepare(&sql) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(rusqlite::params![since_ms, sql_limit, agent_filter], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)? != 0,
                row_sums(r, 7)?,
                r.get::<_, i64>(13)?,
                r.get::<_, i64>(14)?,
                r.get::<_, String>(15)?,
                r.get::<_, String>(16)?,
                r.get::<_, String>(17)?,
            ))
        }) else {
            return Vec::new();
        };
        let mut refs: Vec<SessionUsageRef> = Vec::new();
        for (agent, session_id, parent, project, model, provider, is_local_free, sums, first, last, title, cwd, surface) in rows.flatten() {
            let Ok(agent) = AgentKind::from_str(&agent) else { continue };
            if let Some(client) = client {
                if crate::clients::client_id(agent, Some(&surface)) != client.id
                    || (refs.len() >= limit && !refs.iter().any(|row| row.session_id == session_id))
                {
                    continue;
                }
            }
            let cost = pricing.cost(agent, &provider, &model, is_local_free, &sums.tokens());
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
                if existing.title.is_none() && !title.trim().is_empty() {
                    existing.title = Some(title);
                }
                if existing.cwd.is_none() && !cwd.trim().is_empty() {
                    existing.cwd = Some(cwd.clone());
                }
                if existing.project == "未知项目" && !project.trim().is_empty() && project != "未知项目" {
                    existing.project = project;
                }
                if existing.client_surface.is_none() && !surface.trim().is_empty() {
                    existing.client_surface = Some(surface);
                }
                existing.last_at_ms = existing.last_at_ms.max(last);
            } else {
                let resolved_project = if !project.trim().is_empty() && project != "未知项目" {
                    project
                } else {
                    std::path::Path::new(cwd.trim_end_matches(['\\', '/']))
                        .file_name()
                        .and_then(|n| n.to_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| "未知项目".into())
                };
                refs.push(SessionUsageRef {
                    agent,
                    parent_session_id: if parent.is_empty() { None } else { Some(parent) },
                    title: if title.trim().is_empty() { None } else { Some(title) },
                    cwd: if cwd.trim().is_empty() { None } else { Some(cwd) },
                    client_surface: if surface.trim().is_empty() { None } else { Some(surface) },
                    session_id: session_id.clone(),
                    project: resolved_project,
                    model,
                    tokens: sums.tokens(),
                    total_tokens: sums.total(),
                    cost_usd: cost,
                    calls: sums.calls,
                    first_at_ms: first,
                    last_at_ms: last,
                    cache_hit_rate: hit_rate(&sums),
                    turn_count: 0,
                    context_used: 0,
                    context_window: 0,
                    turn_bars: Vec::new(),
                });
            }
        }
        refs.sort_by(|a, b| {
            b.last_at_ms
                .cmp(&a.last_at_ms)
                .then_with(|| b.total_tokens.cmp(&a.total_tokens))
        });
        refs.truncate(limit);
        self.enrich_session_refs(&mut refs);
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
            if row.compacted {
                turn.compacted = true;
            }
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
        let contexts = largest_contexts(&self.conn);
        let largest_session = contexts
            .get(&(agent.cli_arg().to_string(), session_model.clone()))
            .copied()
            .unwrap_or(0);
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
                let turn_largest = contexts
                    .get(&(agent.cli_arg().to_string(), model.clone()))
                    .copied()
                    .unwrap_or(0);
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
}
