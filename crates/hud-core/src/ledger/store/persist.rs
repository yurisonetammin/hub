//! Incremental-parse checkpoints, session cache and meta key/value storage.
use super::UsageStore;
use crate::agents::types::FileCursor;
use crate::protocol::SessionView;
use chrono::Utc;
use std::path::PathBuf;

impl UsageStore {
    // --------------------------------------------------- incremental checkpoints

    pub fn save_cursors(&self, cursors: &[(PathBuf, FileCursor)]) {
        if cursors.is_empty() {
            return;
        }
        let tx = match self.conn.unchecked_transaction() {
            Ok(tx) => tx,
            Err(_) => return,
        };
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO ingestion_checkpoint(path,byte_offset,line_no,file_size,modified_ms,file_id,updated_at_ms)
                     VALUES(?1,?2,?3,?4,?5,?6,?7)
                     ON CONFLICT(path) DO UPDATE SET
                        byte_offset=excluded.byte_offset, line_no=excluded.line_no,
                        file_size=excluded.file_size, modified_ms=excluded.modified_ms,
                        file_id=excluded.file_id, updated_at_ms=excluded.updated_at_ms",
                )
                .expect("ingestion_checkpoint upsert");
            let now_ms = Utc::now().timestamp_millis();
            for (path, cur) in cursors {
                let _ = stmt.execute(rusqlite::params![
                    path.to_string_lossy(),
                    cur.byte_offset as i64,
                    cur.line_no as i64,
                    cur.file_size as i64,
                    cur.modified_ms,
                    cur.file_id,
                    now_ms,
                ]);
            }
        }
        let _ = tx.commit();
    }

    pub fn load_cursors(&self) -> Vec<(PathBuf, FileCursor)> {
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT path,byte_offset,line_no,file_size,modified_ms,file_id FROM ingestion_checkpoint",
        ) else {
            return Vec::new();
        };
        let rows = stmt.query_map([], |r| {
            Ok((
                PathBuf::from(r.get::<_, String>(0)?),
                FileCursor {
                    byte_offset: r.get::<_, i64>(1)?.max(0) as u64,
                    line_no: r.get::<_, i64>(2)?.max(0) as u64,
                    file_size: r.get::<_, i64>(3)?.max(0) as u64,
                    modified_ms: r.get(4)?,
                    file_id: r.get(5)?,
                },
            ))
        });
        match rows {
            Ok(rows) => rows.flatten().collect(),
            Err(_) => Vec::new(),
        }
    }

    // --------------------------------------------------------- session cache & meta

    // ------------------------------------------------------------ session cache

    /// Persists the most recent UI sessions so the HUD rebuilds them instantly
    /// after a restart (scanner deltas merge into these on the next pass).
    pub fn save_sessions(&self, sessions: &[SessionView]) {
        let Ok(json) = serde_json::to_string(sessions) else { return };
        self.set_meta("sessions_snapshot", &json);
    }

    pub fn load_sessions(&self) -> Vec<SessionView> {
        self.get_meta("sessions_snapshot")
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    // ------------------------------------------------------------- meta key/value

    pub fn set_meta(&self, key: &str, value: &str) {
        let _ = self.conn.execute(
            "INSERT INTO ledger_meta(key,value) VALUES(?1,?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            rusqlite::params![key, value],
        );
    }

    pub fn get_meta(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("SELECT value FROM ledger_meta WHERE key=?1", rusqlite::params![key], |r| {
                r.get::<_, String>(0)
            })
            .ok()
    }

    pub fn delete_meta(&self, key: &str) {
        let _ = self.conn.execute("DELETE FROM ledger_meta WHERE key=?1", rusqlite::params![key]);
    }
}
