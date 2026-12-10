//! Checkpoint hydration and persistence for the watcher's incremental cursors
//! (split from `watchers.rs` for file-size limits).
use super::{fs_watch, LOOK_ACTIVE_WINDOW_MS, SEEN_IDS_CAP, TRACKER_BLOB_KEY};
use crate::agents::types::{FileCursor, SessionMeta, TrackerState};
use crate::state::HudStateManager;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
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

/// Pass bookkeeping for the look: a cursor whose read position advanced drew
/// new content, and that moment is what the look ranks it by. A file whose
/// stamps alone moved was rewritten without yielding anything for the scanners
/// and stops counting by its last write, so a client churning hundreds of data
/// files cannot push a session at work out of the look (agenthub 61701569: 453
/// rewritten containers held every look slot and a Codex rollout waited for
/// the folder walk).
pub(super) fn note_look_activity(
    cursors: &HashMap<PathBuf, FileCursor>,
    prev: &mut HashMap<PathBuf, FileCursor>,
    activity: &mut HashMap<PathBuf, i64>,
    churn: &mut HashSet<PathBuf>,
    now_ms: i64,
) {
    activity.retain(|path, _| cursors.contains_key(path));
    churn.retain(|path| cursors.contains_key(path));
    for (path, cursor) in cursors {
        let grew = match prev.get(path) {
            Some(prev) => {
                prev.byte_offset != cursor.byte_offset
                    || prev.line_no != cursor.line_no
                    || prev.file_id != cursor.file_id
            }
            None => cursor.byte_offset > 0 || cursor.line_no > 0,
        };
        let rewritten = match prev.get(path) {
            Some(prev) => {
                prev.modified_ms != cursor.modified_ms || prev.file_size != cursor.file_size
            }
            None => true,
        };
        if grew {
            activity.insert(path.clone(), now_ms);
            churn.remove(path);
        } else if rewritten && prev.contains_key(path) {
            churn.insert(path.clone());
        }
    }
    *prev = cursors.clone();
}

/// Slots the look reserves for files that yielded content in a recent pass, so
/// a session that is being written keeps a slot even when hundreds of peers
/// tie on the same first-pass stamp.
pub(super) const LOOK_RESERVED: usize = 16;
/// A file whose last productive read is at least this recent keeps a reserved
/// slot (agenthub 61701569 follow-up: 121 tied candidates, 64 slots, and a
/// session appending without fs events never reached the top of the tie).
pub(super) const LOOK_RECENT_MS: i64 = 5 * 60 * 1000;

/// The look's rotating roster: which slice of the ranking the next round
/// stat-checks. Ranking alone let one tie decide the whole budget, so a file
/// at the bottom of that tie was never looked at; the reserved head keeps
/// recently productive sessions, and the remaining budget walks the rest, so
/// every candidate is inspected within `ceil(rest / budget)` rounds.
#[derive(Default)]
pub(super) struct LookRoster {
    offset: usize,
}

impl LookRoster {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// `ranked` is newest-first `(path, rank, modified_ms)`. Returns at most
    /// `max` paths: up to [`LOOK_RESERVED`] recently productive ones, then a
    /// window over the tail that advances every call.
    pub(super) fn pick(
        &mut self,
        ranked: &[(PathBuf, i64, i64)],
        max: usize,
        now_ms: i64,
    ) -> Vec<PathBuf> {
        if ranked.len() <= max {
            self.offset = 0;
            return ranked.iter().map(|(path, _, _)| path.clone()).collect();
        }
        let reserved = LOOK_RESERVED.min(max);
        let mut picked: Vec<PathBuf> = Vec::with_capacity(max);
        let mut tail: Vec<&PathBuf> = Vec::new();
        for (path, rank, _) in ranked {
            let recent = *rank >= now_ms.saturating_sub(LOOK_RECENT_MS);
            if recent && picked.len() < reserved {
                picked.push(path.clone());
            } else {
                tail.push(path);
            }
        }
        let budget = max.saturating_sub(picked.len()).max(1);
        if !tail.is_empty() {
            let start = self.offset % tail.len();
            for step in 0..budget.min(tail.len()) {
                picked.push(tail[(start + step) % tail.len()].clone());
            }
            self.offset = (start + budget) % tail.len();
        }
        picked
    }
}

/// The candidates that enter the look's ranking: recently written, never
/// rewritten-without-yield, newest productive read first, last write as the
/// tie-break.
fn ranked_candidates(
    tracker: &TrackerState,
    activity: &HashMap<PathBuf, i64>,
    churn: &HashSet<PathBuf>,
    now_ms: i64,
) -> Vec<(PathBuf, i64, i64)> {
    let mut recent: Vec<(PathBuf, i64, i64)> = tracker
        .cursors
        .iter()
        .filter(|(path, cursor)| {
            !churn.contains(*path)
                && cursor.modified_ms > 0
                && now_ms.saturating_sub(cursor.modified_ms) <= LOOK_ACTIVE_WINDOW_MS
        })
        .map(|(path, cursor)| {
            let rank = activity.get(path).copied().unwrap_or(cursor.modified_ms);
            // Same-rank ties go to the file written last, so a session that is
            // mid-write wins against peers from the same big first pass.
            (path.clone(), rank, cursor.modified_ms)
        })
        .collect();
    recent.sort_by_key(|a| std::cmp::Reverse((a.1, a.2)));
    recent
}

/// Stat-only check of the picked files; anything whose `(len, modified)`
/// differs from the stored cursor becomes an event for the next pass.
fn stat_changed(tracker: &TrackerState, paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths
        .into_iter()
        .filter(|path| {
            tracker.cursors.get(path).is_some_and(|cursor| {
                std::fs::metadata(path).is_ok_and(|meta| fs_watch::stat_differs(cursor, &meta))
            })
        })
        .collect()
}

/// How many files enter the look's ranking this round (harness metric).
#[cfg(test)]
pub(super) fn look_candidates(
    tracker: &TrackerState,
    activity: &HashMap<PathBuf, i64>,
    churn: &HashSet<PathBuf>,
) -> usize {
    ranked_candidates(tracker, activity, churn, Utc::now().timestamp_millis()).len()
}

/// The pre-fix selection: the head of the ranking only, ties broken by last
/// write. Kept for the before/after harness and its unit test — production
/// uses [`stale_active_files_rotating`].
#[cfg(test)]
pub(super) fn stale_active_files(
    tracker: &TrackerState,
    activity: &HashMap<PathBuf, i64>,
    churn: &HashSet<PathBuf>,
    max: usize,
) -> Vec<PathBuf> {
    let mut ranked = ranked_candidates(tracker, activity, churn, Utc::now().timestamp_millis());
    ranked.truncate(max);
    stat_changed(tracker, ranked.into_iter().map(|(path, _, _)| path).collect())
}

/// Stat-only check of recently active files (no reading), newest productive
/// read first, at most `max` files. The rank is the last read that drew new
/// content (`activity`); a file with none yet — a session just begun, its
/// first line still partial — and a productive file with no fresh entry
/// (hydrated after a restart) count by their last write; rewritten-without-
/// yield files (`churn`) never count. Any file whose `(len, modified)` differs
/// from the stored cursor is returned as an event so the next pass re-reads it
/// — this covers writes that fs events miss.
pub(super) fn stale_active_files_rotating(
    tracker: &TrackerState,
    activity: &HashMap<PathBuf, i64>,
    churn: &HashSet<PathBuf>,
    max: usize,
    roster: &mut LookRoster,
) -> Vec<PathBuf> {
    let now_ms = Utc::now().timestamp_millis();
    let ranked = ranked_candidates(tracker, activity, churn, now_ms);
    let picked = roster.pick(&ranked, max, now_ms);
    stat_changed(tracker, picked)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranked(count: usize, now_ms: i64) -> Vec<(PathBuf, i64, i64)> {
        (0..count)
            .map(|index| {
                (
                    PathBuf::from(format!("C:\\fake\\file-{index:04}.jsonl")),
                    now_ms,
                    now_ms,
                )
            })
            .collect()
    }

    /// A tie of 121 candidates with 64 slots: every file — including the one
    /// ranked last — is picked within a bounded number of rounds.
    #[test]
    fn the_roster_covers_every_tied_candidate_within_bounded_rounds() {
        let now_ms = 1_000_000;
        let all = ranked(121, now_ms);
        let max = 64;
        let mut roster = LookRoster::new();
        let mut seen: HashSet<PathBuf> = HashSet::new();
        let mut rounds = 0;
        while seen.len() < all.len() && rounds < 10 {
            for path in roster.pick(&all, max, now_ms) {
                seen.insert(path);
            }
            rounds += 1;
        }
        assert_eq!(seen.len(), all.len(), "every candidate is looked at");
        assert!(rounds <= 4, "covered in {rounds} rounds");
        assert!(seen.contains(&all[120].0), "the last-ranked file is reached");
    }

    /// A recently productive file keeps a reserved slot even when it is
    /// ranked behind the whole tie.
    #[test]
    fn recently_productive_files_keep_a_reserved_slot() {
        let now_ms = 1_000_000;
        let mut all = ranked(200, now_ms - 10 * 60 * 1000);
        all.push((PathBuf::from("C:\\fake\\working.jsonl"), now_ms, now_ms));
        let mut roster = LookRoster::new();
        for _ in 0..3 {
            let picked = roster.pick(&all, 64, now_ms);
            assert_eq!(picked.len(), 64);
            assert_eq!(picked[0], PathBuf::from("C:\\fake\\working.jsonl"));
        }
    }

    /// Nothing is dropped or duplicated inside one round.
    #[test]
    fn a_round_never_repeats_or_exceeds_the_budget() {
        let now_ms = 1_000_000;
        let all = ranked(500, now_ms);
        let mut roster = LookRoster::new();
        for _ in 0..5 {
            let picked = roster.pick(&all, 64, now_ms);
            assert_eq!(picked.len(), 64);
            assert_eq!(picked.iter().collect::<HashSet<_>>().len(), 64);
        }
    }
}
