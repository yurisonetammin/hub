//! Event-row and mark loaders for the per-session breakdown (split from
//! `sessions.rs` for file-size limits).
use crate::ledger::store::{EventRow, MarkRow, UsageStore};
use crate::protocol::{AgentKind, TokenBreakdown};

impl UsageStore {
    pub(crate) fn session_event_rows(&self, agent: AgentKind, session_id: &str) -> Option<Vec<EventRow>> {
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

    pub(crate) fn session_marks(&self, agent: AgentKind, session_id: &str) -> Vec<MarkRow> {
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
