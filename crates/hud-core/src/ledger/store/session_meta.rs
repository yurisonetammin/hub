//! Batch session-metadata writes and missing-title queries on `UsageStore`
//! (supports startup `TrackerState.session_meta` sync and on-disk title backfill).
use super::UsageStore;
use crate::protocol::AgentKind;
use chrono::Utc;
use std::collections::HashMap;
use std::str::FromStr;

#[derive(Debug, Clone)]
pub struct SessionMetaWrite {
    pub agent: AgentKind,
    pub session_id: String,
    pub project: Option<String>,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub client_surface: Option<String>,
}

impl UsageStore {
    /// Batch-upserts real conversation metadata (`project`, `title`, `cwd`, `client_surface`)
    /// into `session_mapping` in one transaction without overwriting existing non-empty fields
    /// with empty values. Returns the number of rows upserted.
    pub fn write_session_meta_batch(&self, rows: &[SessionMetaWrite]) -> usize {
        if rows.is_empty() {
            return 0;
        }
        let Ok(tx) = self.conn.unchecked_transaction() else {
            return 0;
        };
        let mut written = 0usize;
        {
            let Ok(mut stmt) = tx.prepare(
                "INSERT INTO session_mapping(agent,session_id,project,parent_id,title,cwd,client_surface,updated_at_ms)
                 VALUES(?1,?2,?3,NULL,?4,?5,?6,?7)
                 ON CONFLICT(agent,session_id) DO UPDATE SET
                    project=CASE WHEN excluded.project<>'' THEN excluded.project ELSE session_mapping.project END,
                    title=CASE WHEN excluded.title<>'' THEN excluded.title ELSE session_mapping.title END,
                    cwd=CASE WHEN excluded.cwd<>'' THEN excluded.cwd ELSE session_mapping.cwd END,
                    client_surface=CASE WHEN excluded.client_surface<>'' THEN excluded.client_surface ELSE session_mapping.client_surface END,
                    updated_at_ms=excluded.updated_at_ms",
            ) else {
                return 0;
            };
            let now_ms = Utc::now().timestamp_millis();
            for row in rows {
                let project = row.project.as_deref().map(str::trim).unwrap_or("");
                let cwd = row.cwd.as_deref().map(str::trim).unwrap_or("");
                let title = row.title.as_deref().map(str::trim).unwrap_or("");
                let surface = row.client_surface.as_deref().map(str::trim).unwrap_or("");
                if project.is_empty() && cwd.is_empty() && title.is_empty() && surface.is_empty() {
                    continue;
                }
                if stmt
                    .execute(rusqlite::params![
                        row.agent.cli_arg(),
                        row.session_id,
                        project,
                        title,
                        cwd,
                        surface,
                        now_ms,
                    ])
                    .is_ok()
                {
                    written += 1;
                }
            }
        }
        if tx.commit().is_ok() {
            written
        } else {
            0
        }
    }

    /// Returns distinct `(agent, session_id)` present in `usage_bucket` within the
    /// last `days` days whose `session_mapping.title` or `cwd` is missing/empty,
    /// ordered most recent first.
    pub fn sessions_missing_meta(&self, days: i64, limit: usize) -> Vec<(AgentKind, String)> {
        let cutoff_ms = Utc::now().timestamp_millis() - days.max(1) * 86_400_000;
        let sql = "SELECT e.agent, e.session_id
                   FROM usage_bucket e
                   LEFT JOIN session_mapping sm
                     ON sm.agent = e.agent AND sm.session_id = e.session_id
                   WHERE e.at_ms >= ?1
                     AND e.session_id <> ''
                     AND (COALESCE(sm.title, '') = '' OR COALESCE(sm.cwd, '') = '')
                   GROUP BY e.agent, e.session_id
                   ORDER BY MAX(e.at_ms) DESC
                   LIMIT ?2";
        let Ok(mut stmt) = self.conn.prepare(sql) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(rusqlite::params![cutoff_ms, limit as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        }) else {
            return Vec::new();
        };
        rows.flatten()
            .filter_map(|(agent, sid)| AgentKind::from_str(&agent).ok().map(|k| (k, sid)))
            .collect()
    }

    /// Maps `session_id -> Vec<AgentKind>` for sessions recorded in `usage_bucket`
    /// over the last `days` days (used to attribute bare UUID keys in `TrackerState.session_meta`).
    pub fn known_session_agents(&self, days: i64) -> HashMap<String, Vec<AgentKind>> {
        let cutoff_ms = Utc::now().timestamp_millis() - days.max(1) * 86_400_000;
        let sql = "SELECT DISTINCT agent, session_id
                   FROM usage_bucket
                   WHERE at_ms >= ?1 AND session_id <> ''";
        let Ok(mut stmt) = self.conn.prepare(sql) else {
            return HashMap::new();
        };
        let Ok(rows) = stmt.query_map(rusqlite::params![cutoff_ms], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        }) else {
            return HashMap::new();
        };
        let mut map: HashMap<String, Vec<AgentKind>> = HashMap::new();
        for (agent, sid) in rows.flatten() {
            if let Ok(kind) = AgentKind::from_str(&agent) {
                let list = map.entry(sid).or_default();
                if !list.contains(&kind) {
                    list.push(kind);
                }
            }
        }
        map
    }
}
