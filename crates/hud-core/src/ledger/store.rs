//! Embedded SQLite storage for the usage ledger (`ledger.sqlite`).
//!
//! Replaces the append-only JSONL ledger: writes go through idempotent upserts in
//! short transactions (WAL mode, 16 MiB journal cap), reads are index-backed SQL
//! aggregations, and incremental-parse checkpoints survive restarts. Usage rows are
//! never rewritten when prices change — cost is derived at query time.
use crate::protocol::{AgentKind, TokenBreakdown};
use chrono::{DateTime, Local, Utc};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

pub const SCHEMA_VERSION: i32 = 1;
/// Alignment of `usage_bucket` rows: 15-minute UTC buckets.
pub const BUCKET_MS: i64 = 900_000;

#[derive(Debug, Clone)]
pub struct EventRow {
    pub agent: AgentKind,
    pub session_id: String,
    pub event_key: String,
    pub timestamp_ms: i64,
    pub project: String,
    pub model: String,
    pub provider: Option<String>,
    pub is_local_free: bool,
    pub tokens: TokenBreakdown,
    pub duration_ms: Option<u64>,
    pub context_window: Option<u64>,
    pub compacted: bool,
    pub tools: Vec<String>,
}

impl EventRow {
    pub fn date(&self) -> String {
        local_date_str(self.timestamp_ms)
    }
    /// Prompt-side tokens (fresh input + cache traffic), the basis for context fill.
    pub fn context_used(&self) -> u64 {
        self.tokens.prompt()
    }
}

#[derive(Debug, Clone)]
pub struct MarkRow {
    pub agent: AgentKind,
    pub session_id: String,
    pub at_ms: i64,
    /// 0 = prompt start, 1 = compaction.
    pub kind: u8,
}

pub struct UsageStore {
    pub(crate) conn: Connection,
}

/// Local-timezone `YYYY-MM-DD` for a UTC millisecond timestamp.
pub fn local_date_str(timestamp_ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(timestamp_ms)
        .map(|dt| dt.with_timezone(&Local).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| Local::now().format("%Y-%m-%d").to_string())
}

pub fn bucket_start(at_ms: i64) -> i64 {
    at_ms - at_ms.rem_euclid(BUCKET_MS)
}

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS usage_event(
    agent TEXT NOT NULL,
    session_id TEXT NOT NULL,
    event_key TEXT NOT NULL,
    at_ms INTEGER NOT NULL,
    date TEXT NOT NULL DEFAULT '',
    project TEXT NOT NULL DEFAULT '',
    model TEXT NOT NULL DEFAULT '',
    provider TEXT,
    is_local_free INTEGER NOT NULL DEFAULT 0,
    input INTEGER NOT NULL DEFAULT 0,
    output INTEGER NOT NULL DEFAULT 0,
    reasoning INTEGER NOT NULL DEFAULT 0,
    cache_read INTEGER NOT NULL DEFAULT 0,
    cache_write INTEGER NOT NULL DEFAULT 0,
    duration_ms INTEGER,
    context_window INTEGER,
    compacted INTEGER NOT NULL DEFAULT 0,
    tools TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY(agent, session_id, event_key)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS usage_event_at ON usage_event(at_ms);
CREATE INDEX IF NOT EXISTS usage_event_session ON usage_event(agent, session_id, at_ms);
CREATE INDEX IF NOT EXISTS usage_event_model ON usage_event(model, at_ms);
CREATE INDEX IF NOT EXISTS usage_event_date ON usage_event(date);
CREATE TABLE IF NOT EXISTS usage_bucket(
    agent TEXT NOT NULL,
    model TEXT NOT NULL,
    at_ms INTEGER NOT NULL,
    input INTEGER NOT NULL DEFAULT 0,
    output INTEGER NOT NULL DEFAULT 0,
    reasoning INTEGER NOT NULL DEFAULT 0,
    cache_read INTEGER NOT NULL DEFAULT 0,
    cache_write INTEGER NOT NULL DEFAULT 0,
    updated_at_ms INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(agent, model, at_ms)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS usage_bucket_at ON usage_bucket(at_ms);
CREATE TABLE IF NOT EXISTS usage_mark(
    agent TEXT NOT NULL,
    session_id TEXT NOT NULL,
    at_ms INTEGER NOT NULL,
    kind INTEGER NOT NULL,
    PRIMARY KEY(agent, session_id, at_ms, kind)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS model_context(
    agent TEXT NOT NULL,
    model TEXT NOT NULL,
    largest INTEGER NOT NULL,
    PRIMARY KEY(agent, model)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS session_mapping(
    agent TEXT NOT NULL,
    session_id TEXT NOT NULL,
    project TEXT NOT NULL DEFAULT '',
    parent_id TEXT,
    updated_at_ms INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(agent, session_id)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS ingestion_checkpoint(
    path TEXT PRIMARY KEY,
    byte_offset INTEGER NOT NULL DEFAULT 0,
    line_no INTEGER NOT NULL DEFAULT 0,
    file_size INTEGER NOT NULL DEFAULT 0,
    modified_ms INTEGER NOT NULL DEFAULT 0,
    file_id TEXT,
    updated_at_ms INTEGER NOT NULL DEFAULT 0
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS ledger_meta(key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
"#;

mod persist;
mod writes;

impl UsageStore {
    /// Opens (or creates) the ledger database. A corrupted file is rebuilt from
    /// scratch: agents' transcripts are the source of truth, so losing derived
    /// rows is always recoverable.
    pub fn open(path: &Path) -> Result<Self, rusqlite::Error> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match Self::open_connection(path) {
            Ok(store) => Ok(store),
            Err(err) if is_corruption(&err) => {
                tracing::warn!("ledger database corrupt ({err}); rebuilding {}", path.display());
                for suffix in ["", "-wal", "-shm"] {
                    let mut p = path.as_os_str().to_owned();
                    p.push(suffix);
                    let _ = std::fs::remove_file(PathBuf::from(p));
                }
                Self::open_connection(path)
            }
            Err(err) => Err(err),
        }
    }

    fn open_connection(path: &Path) -> Result<Self, rusqlite::Error> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        // WAL keeps concurrent reads cheap; the size limit stops a single large
        // burst from permanently growing the -wal file after checkpointing.
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA journal_size_limit=16777216;
             PRAGMA synchronous=NORMAL;
             PRAGMA foreign_keys=OFF;",
        )?;
        conn.execute_batch(SCHEMA_SQL)?;
        migrate(&conn)?;
        Ok(Self { conn })
    }


    /// Ephemeral store for tests and fallback paths.
    pub fn open_in_memory() -> Result<Self, rusqlite::Error> {
        let conn = Connection::open_in_memory()?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA journal_mode=MEMORY;
             PRAGMA synchronous=OFF;",
        )?;
        conn.execute_batch(SCHEMA_SQL)?;
        migrate(&conn)?;
        Ok(Self { conn })
    }

    // ------------------------------------------------------------- maintenance

    // ---------------------------------------------------------------- maintenance

    /// Removes usage rows older than `cutoff_ms`. Returns pruned row counts.
    pub fn prune_older_than(&self, cutoff_ms: i64) -> (usize, usize, usize) {
        let _ = self.conn.execute("DELETE FROM usage_event WHERE at_ms < ?1", rusqlite::params![cutoff_ms]);
        let _ = self.conn.execute("DELETE FROM usage_bucket WHERE at_ms < ?1", rusqlite::params![cutoff_ms]);
        let _ = self.conn.execute("DELETE FROM usage_mark WHERE at_ms < ?1", rusqlite::params![cutoff_ms]);
        let events = self.conn.changes() as usize;
        (events, 0, 0)
    }

    pub fn vacuum(&self) {
        let _ = self.conn.execute_batch("PRAGMA incremental_vacuum; VACUUM;");
    }

    /// Drops all usage data but keeps checkpoints and settings.
    pub fn clear_usage(&self) {
        let _ = self.conn.execute_batch(
            "DELETE FROM usage_event; DELETE FROM usage_bucket; DELETE FROM usage_mark;
             DELETE FROM model_context; DELETE FROM session_mapping; DELETE FROM ledger_meta WHERE key='sessions_snapshot';",
        );
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct TokenDelta {
    pub input: i64,
    pub output: i64,
    pub reasoning: i64,
    pub cache_read: i64,
    pub cache_write: i64,
}

impl TokenDelta {
    fn any(&self) -> bool {
        self.input != 0 || self.output != 0 || self.reasoning != 0 || self.cache_read != 0 || self.cache_write != 0
    }
}

fn is_corruption(err: &rusqlite::Error) -> bool {
    matches!(
        err,
        rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error { code: rusqlite::ffi::ErrorCode::DatabaseCorrupt | rusqlite::ffi::ErrorCode::NotADatabase, .. },
            _,
        )
    )
}

fn migrate(conn: &Connection) -> Result<(), rusqlite::Error> {
    let version: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < SCHEMA_VERSION {
        // v1 is the initial schema; future migrations chain here.
        conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::types::FileCursor;
    use tempfile::TempDir;

    fn row(event_key: &str, at_ms: i64, input: u64, output: u64, read: u64, write: u64) -> EventRow {
        EventRow {
            agent: AgentKind::ClaudeCode,
            session_id: "s1".into(),
            event_key: event_key.into(),
            timestamp_ms: at_ms,
            project: "proj".into(),
            model: "claude-sonnet".into(),
            provider: Some("anthropic".into()),
            is_local_free: false,
            tokens: TokenBreakdown { input, output, reasoning: 0, cache_read: read, cache_write: write },
            duration_ms: Some(1_500),
            context_window: Some(200_000),
            compacted: false,
            tools: vec!["Bash".into()],
        }
    }

    #[test]
    fn upsert_updates_bucket_by_delta_and_counts_new_rows() {
        let dir = TempDir::new().unwrap();
        let store = UsageStore::open(&dir.path().join("ledger.sqlite")).unwrap();
        let now = Utc::now().timestamp_millis();

        assert_eq!(store.write_events(&[row("k1", now, 100, 10, 50, 5)]), 1);
        // Same key re-emitted with grown counters: row updated, bucket gets only the delta.
        assert_eq!(store.write_events(&[row("k1", now, 150, 12, 60, 5)]), 0);

        let mut stmt = store.conn.prepare("SELECT input,output,cache_read FROM usage_bucket").unwrap();
        let b: (i64, i64, i64) = stmt.query_row([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(b, (150, 12, 60));
    }

    #[test]
    fn cursors_round_trip() {
        let dir = TempDir::new().unwrap();
        let store = UsageStore::open(&dir.path().join("ledger.sqlite")).unwrap();
        let path = PathBuf::from(r"E:\tmp\transcript.jsonl");
        store.save_cursors(&[(path.clone(), FileCursor {
            byte_offset: 4096, line_no: 33, file_size: 8192, modified_ms: 123, file_id: Some("id".into()),
        })]);
        let loaded = store.load_cursors();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].0, path);
        assert_eq!(loaded[0].1.byte_offset, 4096);
        assert_eq!(loaded[0].1.line_no, 33);
    }

    #[test]
    fn clear_usage_keeps_checkpoints() {
        let dir = TempDir::new().unwrap();
        let store = UsageStore::open(&dir.path().join("ledger.sqlite")).unwrap();
        let now = Utc::now().timestamp_millis();
        store.write_events(&[row("k1", now, 10, 1, 0, 0)]);
        store.save_cursors(&[(PathBuf::from("p"), FileCursor::default())]);
        store.clear_usage();
        assert!(store.load_cursors().len() == 1);
        let n: i64 = store.conn.query_row("SELECT COUNT(*) FROM usage_event", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }
}
