//! Idempotent event/mark/session-fact writes with 15-minute bucket deltas.
use super::bucket_delta::{apply_bucket, OldEvent};
use super::{bucket_start, EventRow, MarkRow, UsageStore};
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
                "SELECT input,output,reasoning,cache_read,cache_write,at_ms,date,project,model,COALESCE(provider,''),is_local_free
                 FROM usage_event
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
                    "INSERT INTO usage_bucket(agent,session_id,project,provider,is_local_free,model,at_ms,date,
                                                input,output,reasoning,cache_read,cache_write,calls,updated_at_ms)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
                     ON CONFLICT(agent,session_id,project,provider,is_local_free,model,at_ms) DO UPDATE SET
                        date=excluded.date,
                        input=input+excluded.input, output=output+excluded.output,
                        reasoning=reasoning+excluded.reasoning,
                        cache_read=cache_read+excluded.cache_read,
                        cache_write=cache_write+excluded.cache_write,
                        calls=calls+excluded.calls,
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
                let old: OldEvent = sel
                    .query_row(
                        rusqlite::params![e.agent.cli_arg(), e.session_id, e.event_key],
                        |r| {
                            Ok(OldEvent {
                                input: r.get::<_, i64>(0)?.max(0),
                                output: r.get::<_, i64>(1)?.max(0),
                                reasoning: r.get::<_, i64>(2)?.max(0),
                                cache_read: r.get::<_, i64>(3)?.max(0),
                                cache_write: r.get::<_, i64>(4)?.max(0),
                                at_ms: r.get(5)?,
                                date: r.get(6)?,
                                project: r.get(7)?,
                                model: r.get(8)?,
                                provider: r.get(9)?,
                                is_local_free: r.get::<_, i64>(10)? != 0,
                            })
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
                let is_new_row = old.is_zero();
                if is_new_row {
                    inserted += 1;
                }

                let agent = e.agent.cli_arg();
                let provider = e.provider.clone().unwrap_or_default();
                let date = e.date();

                // An event whose bucket dimensions changed must first leave the old
                // bucket (tokens + call), then land in the new one.
                let moved = !is_new_row && old.dimensions_differ(e, &provider, &date);
                if moved {
                    apply_bucket(
                        &mut upsert_bucket,
                        agent,
                        &e.session_id,
                        &old.project,
                        &old.provider,
                        old.is_local_free,
                        &old.model,
                        &old.date,
                        bucket_start(old.at_ms),
                        (-old.input, -old.output, -old.reasoning, -old.cache_read, -old.cache_write),
                        -1,
                        now_ms,
                    );
                }

                let (token_delta, call_delta) = if moved {
                    (
                        (
                            e.tokens.input as i64,
                            e.tokens.output as i64,
                            e.tokens.reasoning as i64,
                            e.tokens.cache_read as i64,
                            e.tokens.cache_write as i64,
                        ),
                        1,
                    )
                } else {
                    let old_tokens = (old.input, old.output, old.reasoning, old.cache_read, old.cache_write);
                    let new_tokens = (
                        e.tokens.input as i64,
                        e.tokens.output as i64,
                        e.tokens.reasoning as i64,
                        e.tokens.cache_read as i64,
                        e.tokens.cache_write as i64,
                    );
                    (
                        (
                            new_tokens.0 - old_tokens.0,
                            new_tokens.1 - old_tokens.1,
                            new_tokens.2 - old_tokens.2,
                            new_tokens.3 - old_tokens.3,
                            new_tokens.4 - old_tokens.4,
                        ),
                        if is_new_row { 1 } else { 0 },
                    )
                };
                if token_delta != (0, 0, 0, 0, 0) || call_delta != 0 {
                    apply_bucket(
                        &mut upsert_bucket,
                        agent,
                        &e.session_id,
                        &e.project,
                        &provider,
                        e.is_local_free,
                        &e.model,
                        &date,
                        bucket_start(e.timestamp_ms),
                        token_delta,
                        call_delta,
                        now_ms,
                    );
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

    /// Records real session metadata (project, cwd, title, surface) into `session_mapping`.
    pub fn write_session_meta(
        &self,
        agent: AgentKind,
        session_id: &str,
        project: Option<&str>,
        cwd: Option<&str>,
        title: Option<&str>,
        surface: Option<&str>,
    ) {
        let project = project.map(str::trim).unwrap_or("");
        let cwd = cwd.map(str::trim).unwrap_or("");
        let title = title.map(str::trim).unwrap_or("");
        let surface = surface.map(str::trim).unwrap_or("");
        if project.is_empty() && cwd.is_empty() && title.is_empty() && surface.is_empty() {
            return;
        }
        let now_ms = Utc::now().timestamp_millis();
        let _ = self.conn.execute(
            "INSERT INTO session_mapping(agent,session_id,project,parent_id,title,cwd,client_surface,updated_at_ms)
             VALUES(?1,?2,?3,NULL,?4,?5,?6,?7)
             ON CONFLICT(agent,session_id) DO UPDATE SET
                project=CASE WHEN excluded.project<>'' THEN excluded.project ELSE session_mapping.project END,
                title=CASE WHEN excluded.title<>'' THEN excluded.title ELSE session_mapping.title END,
                cwd=CASE WHEN excluded.cwd<>'' THEN excluded.cwd ELSE session_mapping.cwd END,
                client_surface=CASE WHEN excluded.client_surface<>'' THEN excluded.client_surface ELSE session_mapping.client_surface END,
                updated_at_ms=excluded.updated_at_ms",
            rusqlite::params![agent.cli_arg(), session_id, project, title, cwd, surface, now_ms],
        );
    }

    pub fn read_session_meta(
        &self,
        agent: AgentKind,
        session_id: &str,
    ) -> Option<(Option<String>, Option<String>, Option<String>)> {
        self.conn
            .query_row(
                "SELECT COALESCE(title,''), COALESCE(cwd,''), COALESCE(client_surface,'')
                 FROM session_mapping WHERE agent=?1 AND session_id=?2",
                rusqlite::params![agent.cli_arg(), session_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
            )
            .ok()
            .map(|(t, c, s)| {
                let opt = |v: String| if v.trim().is_empty() { None } else { Some(v) };
                (opt(t), opt(c), opt(s))
            })
    }
}
