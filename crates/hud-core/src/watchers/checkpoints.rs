//! Checkpoint hydration and persistence for the watcher's incremental cursors
//! (split from `watchers.rs` for file-size limits).
use super::{fs_watch, LOOK_ACTIVE_WINDOW_MS, SEEN_IDS_CAP, TRACKER_BLOB_KEY};
use crate::agents::types::{FileCursor, SessionMeta, TrackerState};
use crate::state::HudStateManager;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

pub(super) fn hydrate_checkpoints(state: &HudStateManager, tracker: &mut TrackerState) {
    tracker.cursors = state.ledger_load_cursors().into_iter().collect();
    if let Some(blob) = state.ledger_load_blob(TRACKER_BLOB_KEY) {
        if !restore_tracker_blob(&blob, tracker) {
            tracing::warn!("could not parse tracker checkpoint blob; starting fresh");
        }
    }
}

/// Persist-restore snapshot for everything except file cursors.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct TrackerBlob {
    session_meta: HashMap<String, SessionMeta>,
    seen_ids: Vec<String>,
    custom_kv: HashMap<String, String>,
    cumulative_tokens: HashMap<String, (u64, u64, u64, u64, u64)>,
}

pub(super) fn save_tracker_blob(state: &HudStateManager, tracker: &TrackerState) {
    let blob = TrackerBlob {
        session_meta: tracker.session_meta.clone(),
        seen_ids: tracker.seen_ids.iter().take(SEEN_IDS_CAP).cloned().collect(),
        custom_kv: tracker.custom_kv.clone(),
        cumulative_tokens: tracker.cumulative_tokens.clone(),
    };
    match serde_json::to_string(&blob) {
        Ok(json) => state.ledger_save_blob(TRACKER_BLOB_KEY, &json),
        Err(err) => tracing::warn!(error = %err, "failed to serialize tracker blob"),
    }
}

pub(super) fn restore_tracker_blob(json: &str, tracker: &mut TrackerState) -> bool {
    let Ok(blob) = serde_json::from_str::<TrackerBlob>(json) else {
        return false;
    };
    tracker.session_meta = blob.session_meta;
    tracker.seen_ids = blob.seen_ids.into_iter().collect();
    tracker.custom_kv = blob.custom_kv;
    tracker.cumulative_tokens = blob.cumulative_tokens;
    true
}

pub(super) fn cursor_eq(a: &FileCursor, b: &FileCursor) -> bool {
    a.byte_offset == b.byte_offset
        && a.line_no == b.line_no
        && a.file_size == b.file_size
        && a.modified_ms == b.modified_ms
        && a.file_id == b.file_id
}

/// Diffs `tracker.cursors` against the last-saved snapshot, saves only the
/// changed entries, and merges them into the snapshot. Returns true when the
/// ledger received new data.
pub(super) fn sync_cursors(
    state: &HudStateManager,
    tracker: &TrackerState,
    saved: &mut HashMap<PathBuf, FileCursor>,
) -> bool {
    let mut batch: Vec<(PathBuf, FileCursor)> = Vec::new();
    for (path, cursor) in &tracker.cursors {
        if saved.get(path).is_some_and(|prev| cursor_eq(prev, cursor)) {
            continue;
        }
        batch.push((path.clone(), cursor.clone()));
        saved.insert(path.clone(), cursor.clone());
    }
    if batch.is_empty() {
        return false;
    }
    state.ledger_save_cursors(&batch);
    true
}

/// Cheap change detector for the tracker maps (their values are mutated in place
/// by scanners, so only sizes are observable cheaply; scanner output flags cover
/// in-place value updates).
pub(super) fn tracker_map_signature(tracker: &TrackerState) -> (usize, usize, usize, usize) {
    (
        tracker.session_meta.len(),
        tracker.seen_ids.len(),
        tracker.custom_kv.len(),
        tracker.cumulative_tokens.len(),
    )
}

/// Stat-only check of recently active files (no reading): files whose cursor
/// `modified_ms` is within the last 24h, newest first, at most `max` files. Any
/// file whose `(len, modified)` differs from the stored cursor is returned as an
/// event so the next pass re-reads it — this covers writes that fs events miss.
pub(super) fn stale_active_files(tracker: &TrackerState, max: usize) -> Vec<PathBuf> {
    let now_ms = Utc::now().timestamp_millis();
    let mut recent: Vec<(&PathBuf, &FileCursor)> = tracker
        .cursors
        .iter()
        .filter(|(_, cursor)| {
            cursor.modified_ms > 0
                && now_ms.saturating_sub(cursor.modified_ms) <= LOOK_ACTIVE_WINDOW_MS
        })
        .collect();
    recent.sort_by(|a, b| b.1.modified_ms.cmp(&a.1.modified_ms));
    recent.truncate(max);

    let mut changed = Vec::new();
    for (path, cursor) in recent {
        if let Ok(meta) = std::fs::metadata(path) {
            if fs_watch::stat_differs(cursor, &meta) {
                changed.push(path.clone());
            }
        }
    }
    changed
}
