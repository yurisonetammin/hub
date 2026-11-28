//! Bucket-delta bookkeeping helpers for event writes (split from `writes.rs`
//! for file-size limits).
use super::bucket_start;
use super::EventRow;
use rusqlite::Statement;

/// Previous state of an event row, used for bucket-delta bookkeeping.
#[derive(Default)]
pub(super) struct OldEvent {
    pub(super) input: i64,
    pub(super) output: i64,
    pub(super) reasoning: i64,
    pub(super) cache_read: i64,
    pub(super) cache_write: i64,
    pub(super) at_ms: i64,
    pub(super) date: String,
    pub(super) project: String,
    pub(super) model: String,
    pub(super) provider: String,
    pub(super) is_local_free: bool,
}

impl OldEvent {
    pub(super) fn is_zero(&self) -> bool {
        self.input == 0 && self.output == 0 && self.reasoning == 0 && self.cache_read == 0 && self.cache_write == 0
    }

    pub(super) fn dimensions_differ(&self, e: &EventRow, provider: &str, date: &str) -> bool {
        bucket_start(self.at_ms) != bucket_start(e.timestamp_ms)
            || self.date != date
            || self.project != e.project
            || self.model != e.model
            || self.provider != provider
            || self.is_local_free != e.is_local_free
    }
}

/// Applies a token/call delta to one 15-minute bucket row.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_bucket(
    stmt: &mut Statement<'_>,
    agent: &str,
    session_id: &str,
    project: &str,
    provider: &str,
    is_local_free: bool,
    model: &str,
    date: &str,
    at_ms: i64,
    tokens: (i64, i64, i64, i64, i64),
    calls: i64,
    now_ms: i64,
) {
    let _ = stmt.execute(rusqlite::params![
        agent,
        session_id,
        project,
        provider,
        is_local_free as i64,
        model,
        at_ms,
        date,
        tokens.0,
        tokens.1,
        tokens.2,
        tokens.3,
        tokens.4,
        calls,
        now_ms,
    ]);
}
