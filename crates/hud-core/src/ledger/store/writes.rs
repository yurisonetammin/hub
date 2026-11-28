//! Idempotent event/mark/session-fact writes with 15-minute bucket deltas.
use super::{bucket_start, EventRow, MarkRow, TokenDelta, UsageStore};
use crate::protocol::AgentKind;
use chrono::Utc;

impl UsageStore {
    // ---------------------------------------------------------------- writes

    /// Upserts usage events. Re-emitted `event_key`s update their row in place and
    /// apply the token delta to the 15-minute bucket, so parser retries never
    /// double-count. Returns the number of newly inserted rows.
    pub fn write_events(&self, events: &[EventRow]) -> usize {
        if events.is_empty() {
            return 0;
        }
        let tx = match self.conn.unchecked_transaction() {
            Ok(tx) => tx,
            Err(err) => {
                tracing::warn!("ledger transaction failed: {err}");
                return 0;
            }
        };
        let mut inserted = 0usize;
        {
            let mut sel = match tx.prepare(
                "SELECT input,output,reasoning,cache_read,cache_write FROM usage_event
                 WHERE agent=?1 AND session_id=?2 AND event_key=?3",
            ) {
                Ok(stmt) => stmt,
                Err(err) => {
                    tracing::warn!("ledger prepare failed: {err}");
                    return 0;
                }
            };
            let mut upsert_event = tx
                .prepare(
                    "INSERT INTO usage_event(agent,session_id,event_key,at_ms,date,project,model,
                        provider,is_local_free,input,output,reasoning,cache_read,cache_write,
                        duration_ms,context_window,compacted,tools)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)
                     ON CONFLICT(agent,session_id,event_key) DO UPDATE SET
                        at_ms=excluded.at_ms, date=excluded.date, project=excluded.project,
                        model=excluded.model, provider=excluded.provider,
                        is_local_free=excluded.is_local_free, input=excluded.input,
                        output=excluded.output, reasoning=excluded.reasoning,
                        cache_read=excluded.cache_read, cache_write=excluded.cache_write,
                        duration_ms=excluded.duration_ms, context_window=excluded.context_window,
                        compacted=excluded.compacted, tools=excluded.tools",
                )
                .expect("usage_event upsert");
            let mut upsert_bucket = tx
                .prepare(
                    "INSERT INTO usage_bucket(agent,model,at_ms,input,output,reasoning,cache_read,cache_write,updated_at_ms)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
                     ON CONFLICT(agent,model,at_ms) DO UPDATE SET
                        input=input+excluded.input, output=output+excluded.output,
                        reasoning=reasoning+excluded.reasoning,
                        cache_read=cache_read+excluded.cache_read,
                        cache_write=cache_write+excluded.cache_write,
                        updated_at_ms=excluded.updated_at_ms",
                )
                .expect("usage_bucket upsert");
            let mut note_context = tx
                .prepare(
                    "INSERT INTO model_context(agent,model,largest) VALUES(?1,?2,?3)
                     ON CONFLICT(agent,model) DO UPDATE SET largest=MAX(largest,excluded.largest)",
                )
                .expect("model_context upsert");

            let now_ms = Utc::now().timestamp_millis();
            for e in events {
                let old: (u64, u64, u64, u64, u64) = sel
                    .query_row(
                        rusqlite::params![e.agent.cli_arg(), e.session_id, e.event_key],
                        |r| {
                            Ok((
                                r.get::<_, i64>(0)?.max(0) as u64,
                                r.get::<_, i64>(1)?.max(0) as u64,
                                r.get::<_, i64>(2)?.max(0) as u64,
                                r.get::<_, i64>(3)?.max(0) as u64,
                                r.get::<_, i64>(4)?.max(0) as u64,
                            ))
                        },
                    )
                    .unwrap_or_default();

                let tools_json = serde_json::to_string(&e.tools).unwrap_or_else(|_| "[]".into());
                let ctx_window = e.context_window.map(|v| v as i64);
                let dur = e.duration_ms.map(|v| v as i64);
                if upsert_event
                    .execute(rusqlite::params![
                        e.agent.cli_arg(),
                        e.session_id,
                        e.event_key,
                        e.timestamp_ms,
                        e.date(),
                        e.project,
                        e.model,
                        e.provider,
                        e.is_local_free as i64,
                        e.tokens.input as i64,
                        e.tokens.output as i64,
                        e.tokens.reasoning as i64,
                        e.tokens.cache_read as i64,
                        e.tokens.cache_write as i64,
                        dur,
                        ctx_window,
                        e.compacted as i64,
                        tools_json,
                    ])
                    .is_err()
                {
                    continue;
                }
                if old == (0, 0, 0, 0, 0) {
                    inserted += 1;
                }

                let delta = TokenDelta {
                    input: e.tokens.input as i64 - old.0 as i64,
                    output: e.tokens.output as i64 - old.1 as i64,
                    reasoning: e.tokens.reasoning as i64 - old.2 as i64,
                    cache_read: e.tokens.cache_read as i64 - old.3 as i64,
                    cache_write: e.tokens.cache_write as i64 - old.4 as i64,
                };
                if delta.any() {
                    let _ = upsert_bucket.execute(rusqlite::params![
                        e.agent.cli_arg(),
                        e.model,
                        bucket_start(e.timestamp_ms),
                        delta.input,
                        delta.output,
                        delta.reasoning,
                        delta.cache_read,
                        delta.cache_write,
                        now_ms,
                    ]);
                }
                if e.context_used() > 0 {
                    let _ = note_context.execute(rusqlite::params![
                        e.agent.cli_arg(),
                        e.model,
                        e.context_used() as i64,
                    ]);
                }
            }
        }
        if tx.commit().is_err() {
            return 0;
        }
        inserted
    }

    /// Persists turn-boundary marks (prompt starts and compaction events).
    pub fn write_marks(&self, marks: &[MarkRow]) {
        if marks.is_empty() {
            return;
        }
        let tx = match self.conn.unchecked_transaction() {
            Ok(tx) => tx,
            Err(_) => return,
        };
        {
            let mut stmt = tx
                .prepare("INSERT OR IGNORE INTO usage_mark(agent,session_id,at_ms,kind) VALUES(?1,?2,?3,?4)")
                .expect("usage_mark insert");
            for m in marks {
                let _ = stmt.execute(rusqlite::params![
                    m.agent.cli_arg(),
                    m.session_id,
                    m.at_ms,
                    m.kind as i64,
                ]);
            }
        }
        let _ = tx.commit();
    }

    /// Records session facts (project + parent attribution) for analytics joins.
    pub fn write_session_mapping(&self, rows: &[(AgentKind, &str, Option<&str>, Option<&str>)]) {
        if rows.is_empty() {
            return;
        }
        let tx = match self.conn.unchecked_transaction() {
            Ok(tx) => tx,
            Err(_) => return,
        };
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO session_mapping(agent,session_id,project,parent_id,updated_at_ms)
                     VALUES(?1,?2,?3,?4,?5)
                     ON CONFLICT(agent,session_id) DO UPDATE SET
                        project=CASE WHEN excluded.project<>'' THEN excluded.project ELSE session_mapping.project END,
                        parent_id=COALESCE(excluded.parent_id, session_mapping.parent_id),
                        updated_at_ms=excluded.updated_at_ms",
                )
                .expect("session_mapping upsert");
            let now_ms = Utc::now().timestamp_millis();
            for (agent, session_id, project, parent) in rows {
                let _ = stmt.execute(rusqlite::params![
                    agent.cli_arg(),
                    session_id,
                    project.unwrap_or(""),
                    parent,
                    now_ms,
                ]);
            }
        }
        let _ = tx.commit();
    }
}
