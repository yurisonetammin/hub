//! Enriches `SessionUsageRef` rows with turn-level sparklines, turn counts,
//! latest context utilization, and resolved context windows.
use super::super::largest_contexts;
use crate::ledger::pricing;
use crate::ledger::store::UsageStore;
use crate::protocol::SessionUsageRef;

impl UsageStore {
    pub(crate) fn enrich_session_refs(&self, refs: &mut [SessionUsageRef]) {
        if refs.is_empty() {
            return;
        }
        let contexts = largest_contexts(&self.conn);

        let mut bucket_stmt = self
            .conn
            .prepare(
                "SELECT SUM(input + output + reasoning + cache_write)
                 FROM usage_bucket
                 WHERE agent = ?1 AND session_id = ?2
                 GROUP BY at_ms
                 ORDER BY at_ms ASC",
            )
            .ok();
        let mut mark_stmt = self
            .conn
            .prepare(
                "SELECT COUNT(*) FROM usage_mark WHERE agent = ?1 AND session_id = ?2 AND kind = 0",
            )
            .ok();
        let mut ctx_stmt = self
            .conn
            .prepare(
                "SELECT input + cache_read + cache_write, COALESCE(context_window, 0)
                 FROM usage_event
                 WHERE agent = ?1 AND session_id = ?2
                 ORDER BY at_ms DESC
                 LIMIT 1",
            )
            .ok();
        let mut max_win_stmt = self
            .conn
            .prepare(
                "SELECT COALESCE(MAX(context_window), 0)
                 FROM usage_event
                 WHERE agent = ?1 AND session_id = ?2",
            )
            .ok();

        for r in refs.iter_mut() {
            let agent_str = r.agent.cli_arg();
            if let Some(stmt) = bucket_stmt.as_mut() {
                if let Ok(mapped) = stmt.query_map(rusqlite::params![agent_str, r.session_id], |row| {
                    Ok(row.get::<_, i64>(0)?.max(0) as u64)
                }) {
                    let mut bars: Vec<u64> = mapped.flatten().filter(|&v| v > 0).collect();
                    let bucket_count = bars.len();
                    if bars.len() > 24 {
                        bars.drain(..bars.len() - 24);
                    }
                    r.turn_bars = bars;
                    r.turn_count = bucket_count;
                }
            }
            if let Some(stmt) = mark_stmt.as_mut() {
                if let Ok(count) = stmt.query_row(rusqlite::params![agent_str, r.session_id], |row| {
                    row.get::<_, i64>(0)
                }) {
                    if count > 0 {
                        r.turn_count = count as usize;
                    }
                }
            }
            if r.turn_count == 0 && r.total_tokens > 0 {
                r.turn_count = r.calls.max(1) as usize;
            }

            let mut reported: Option<u64> = None;
            if let Some(stmt) = ctx_stmt.as_mut() {
                if let Ok((used, win)) =
                    stmt.query_row(rusqlite::params![agent_str, r.session_id], |row| {
                        Ok((row.get::<_, i64>(0)?.max(0) as u64, row.get::<_, i64>(1)?.max(0) as u64))
                    })
                {
                    r.context_used = used;
                    if win > 0 {
                        reported = Some(win);
                    }
                }
            }
            if let Some(stmt) = max_win_stmt.as_mut() {
                if let Ok(max_w) =
                    stmt.query_row(rusqlite::params![agent_str, r.session_id], |row| row.get::<_, i64>(0))
                {
                    if max_w > 0 {
                        reported = Some(reported.unwrap_or(0).max(max_w as u64));
                    }
                }
            }
            let largest = contexts
                .get(&(agent_str.to_string(), r.model.clone()))
                .copied()
                .unwrap_or(0);
            r.context_window = pricing::context_window_for(&r.model, reported, largest);
        }
    }
}
