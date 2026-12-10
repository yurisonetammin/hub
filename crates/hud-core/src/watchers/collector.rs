//! The event-driven session collector loop (moved out of `watchers.rs` for the
//! file-size limit): native fs events plus a stat-only look over recently
//! active files trigger scan passes; a 300s reconcile guarantees eventual full
//! coverage; checkpoints persist to the SQLite ledger after every pass.
//!
//! The scheduling state is factored into [`CollectorCore`] so tests and the
//! synthetic-load harness (`perf_load.rs`) can drive looks and passes without
//! spawning the async task.
use super::{
    checkpoints::{
        hydrate_checkpoints, note_look_activity, save_tracker_blob, stale_active_files_rotating,
        sync_cursors, tracker_map_signature, LookRoster,
    },
    families::{family_affected, scanner_families},
    fs_watch, build_scan_context, ProcessProbeFn, WslHomesProbeFn, BLOB_SAVE_EVERY, LOOK,
    LOOK_MAX_FILES, PROBE_EVERY, RECONCILE, SPACING,
};
use crate::agents::{
    self,
    types::{FileCursor, ScanContext, ScanOutput, SessionDelta, TrackerState},
};
use crate::protocol::{SessionSource, SessionStatus};
use crate::state::HudStateManager;
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The collector's scheduling state: cursors plus the per-file activity the
/// look ranks by, and the files rewritten without ever yielding content.
pub(super) struct CollectorCore {
    pub tracker: TrackerState,
    /// Last moment (cursor clock, ms) each file yielded new content to a scanner.
    pub activity: HashMap<PathBuf, i64>,
    /// Files re-read after a rewrite that produced nothing new: they must not
    /// hold look slots by their last write (agenthub 61701569).
    pub churn: HashSet<PathBuf>,
    /// Which slice of the ranking the next look stat-checks.
    pub roster: LookRoster,
    saved_cursors: HashMap<PathBuf, FileCursor>,
    prev_cursors: HashMap<PathBuf, FileCursor>,
    map_signature: (usize, usize, usize, usize),
    pub blob_dirty: bool,
}

impl CollectorCore {
    pub(super) fn hydrate(state: &HudStateManager) -> Self {
        let mut tracker = TrackerState::default();
        hydrate_checkpoints(state, &mut tracker);
        let map_signature = tracker_map_signature(&tracker);
        let cursors = tracker.cursors.clone();
        Self {
            prev_cursors: cursors.clone(),
            saved_cursors: cursors,
            tracker,
            activity: HashMap::new(),
            churn: HashSet::new(),
            roster: LookRoster::new(),
            map_signature,
            blob_dirty: false,
        }
    }

    /// The stat-only look: recently active files whose on-disk state moved are
    /// pushed as change events, exactly like fs events. The reserved head plus
    /// the rotating tail guarantee that a session appending without fs events
    /// is reached within a bounded number of rounds.
    pub(super) fn look(&mut self, watcher: &fs_watch::FileChangeWatcher) -> usize {
        let paths = stale_active_files_rotating(
            &self.tracker,
            &self.activity,
            &self.churn,
            LOOK_MAX_FILES,
            &mut self.roster,
        );
        let pushed = paths.len();
        for path in paths {
            watcher.push_change(path);
        }
        pushed
    }

    /// One scan pass over `changed` (`None` = full reconcile), then the
    /// checkpoint diffs, exactly as the collector loop's tail always did.
    pub(super) fn pass(
        &mut self,
        state: &HudStateManager,
        ctx: &ScanContext,
        changed: Option<&HashSet<PathBuf>>,
    ) -> bool {
        let had_output = scan_once(state, &mut self.tracker, ctx, changed);
        self.finish_pass_bookkeeping();
        self.blob_dirty |= sync_cursors(state, &self.tracker, &mut self.saved_cursors);
        let signature = tracker_map_signature(&self.tracker);
        if signature != self.map_signature {
            self.blob_dirty = true;
            self.map_signature = signature;
        }
        had_output
    }

    fn finish_pass_bookkeeping(&mut self) {
        note_look_activity(
            &self.tracker.cursors,
            &mut self.prev_cursors,
            &mut self.activity,
            &mut self.churn,
            Utc::now().timestamp_millis(),
        );
    }
}

#[cfg(test)]
impl CollectorCore {
    /// Test double for `pass`: runs the synthetic scan, then the same
    /// activity/churn bookkeeping as the real pass (no ledger writes).
    pub(super) fn pass_synthetic(&mut self, scan: impl FnOnce(&mut TrackerState) -> bool) -> bool {
        let had_output = scan(&mut self.tracker);
        self.finish_pass_bookkeeping();
        had_output
    }
}

#[cfg(test)]
use super::checkpoints::stale_active_files;

pub(super) async fn run_session_collector(
    state: HudStateManager,
    process_probe: ProcessProbeFn,
    wsl_homes_probe: WslHomesProbeFn,
) {
    let mut core = CollectorCore::hydrate(&state);
    super::title_backfill::sync_tracker_meta_to_ledger(&state, &core.tracker);
    super::title_backfill::spawn_title_backfill(state.clone(), Arc::clone(&wsl_homes_probe));

    // Watch every top-level dir the scanners read. Roots that fail to register
    // are retried by the watch thread with capped exponential backoff and are
    // re-read on every pass in the meantime.
    let watcher = fs_watch::FileChangeWatcher::new();
    let initial_roots = {
        let extra_homes = if state.config().wsl_scan_enabled {
            wsl_homes_probe()
        } else {
            Vec::new()
        };
        fs_watch::watch_roots(&build_scan_context(extra_homes))
    };
    watcher.start_watching(initial_roots);
    let waker = watcher.waker();

    // First pass runs immediately.
    let ctx = collector_context(&state, &wsl_homes_probe);
    core.pass(&state, &ctx, None);
    probe_processes(&state, &process_probe, Utc::now().timestamp_millis());
    state.prune_and_age_sessions();

    let mut last_pass = Instant::now();
    let mut last_reconcile = Instant::now();
    let mut last_look = Instant::now();
    let mut last_probe = Instant::now();
    let mut last_blob_save = Instant::now();

    loop {
        tokio::select! {
            _ = waker.notified() => {}
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        let now = Instant::now();

        // LOOK: stat-only check (no reading) of recently active files, on its own
        // 3s schedule. Differences become events like any fs change.
        if now.duration_since(last_look) >= LOOK {
            last_look = now;
            core.look(&watcher);
        }

        // Process discovery keeps its own 3s cadence: quiet periods without any
        // fs event must not delay newly started agent processes.
        if now.duration_since(last_probe) >= PROBE_EVERY {
            last_probe = now;
            probe_processes(&state, &process_probe, Utc::now().timestamp_millis());
        }

        // Throttled blob persistence, evaluated every wake so it is never
        // postponed by event bursts.
        if core.blob_dirty && now.duration_since(last_blob_save) >= BLOB_SAVE_EVERY {
            save_tracker_blob(&state, &core.tracker);
            core.blob_dirty = false;
            last_blob_save = now;
        }

        // Due-ness is evaluated from timestamps (never by queueing), so repeated
        // event bursts cannot postpone the reconcile or the look. The 2s spacing
        // is the only gate on execution.
        let reconcile_due = now.duration_since(last_reconcile) >= RECONCILE;
        let activity_pending = watcher.has_pending_activity();
        let spacing_ok = now.duration_since(last_pass) >= SPACING;
        if !(reconcile_due || activity_pending) || !spacing_ok {
            continue;
        }

        // Consume the pending change set first so the pass can skip scanner
        // families the events provably cannot affect (cursors skip the rest).
        let changed = watcher.take_changes();
        let ctx = collector_context(&state, &wsl_homes_probe);
        core.pass(&state, &ctx, changed.as_ref());
        state.prune_and_age_sessions();
        last_pass = Instant::now();
        if reconcile_due {
            last_reconcile = last_pass;
        }
    }
}

/// The scan context the passes run under (built per pass, as before).
fn collector_context(state: &HudStateManager, wsl_homes_probe: &WslHomesProbeFn) -> ScanContext {
    let extra_homes = if state.config().wsl_scan_enabled {
        wsl_homes_probe()
    } else {
        Vec::new()
    };
    build_scan_context(extra_homes)
}

fn scan_once(
    state: &HudStateManager,
    tracker: &mut TrackerState,
    ctx: &ScanContext,
    changed: Option<&HashSet<PathBuf>>,
) -> bool {
    let families = scanner_families(ctx);
    let mut combined = ScanOutput::default();

    let due = |family: &str| -> bool {
        changed.is_none_or(|set| family_affected(family, set, &families))
    };
    if due("codex") {
        combined.extend(agents::codex::scan(ctx, tracker));
    }
    if due("gemini") {
        combined.extend(agents::antigravity::scan(ctx, tracker));
    }
    if due("workbuddy") {
        combined.extend(agents::workbuddy::scan(ctx, tracker));
    }
    if due("claude") {
        combined.extend(agents::claude::scan(ctx, tracker));
    }
    if due("cursor") {
        combined.extend(agents::cursor::scan(ctx, tracker));
    }
    if due("opencode") {
        combined.extend(agents::opencode::scan(ctx, tracker));
    }
    if due("gemini") {
        combined.extend(agents::gemini_cli::scan(ctx, tracker));
    }
    // eco spans ~17 sub-agents with scattered data dirs; it stays always-on and
    // relies on per-file cursors to make unchanged files cheap.
    combined.extend(agents::eco::scan(ctx, tracker));

    // Batched writes: one SQLite transaction + one broadcast per pass.
    let had_output = !combined.sessions.is_empty()
        || !combined.usages.is_empty()
        || !combined.marks.is_empty();
    state.record_usage_marks(std::mem::take(&mut combined.marks));
    state.record_usage_deltas(std::mem::take(&mut combined.usages));
    for session in combined.sessions {
        state.apply_session_delta(session);
    }

    had_output
}

/// One-off process discovery: synthesizes Running sessions for detected agent
/// processes. Runs on its own cadence, independent of filesystem events.
pub(super) fn probe_processes(state: &HudStateManager, process_probe: &ProcessProbeFn, now_ms: i64) {
    for (agent, pid, proc_name) in process_probe() {
        let mut delta = SessionDelta::new(
            agent,
            format!("proc-{}-{}", agent.cli_arg(), pid),
            SessionStatus::Running,
            format!("检测到本地进程 {proc_name} (PID {pid})"),
            now_ms,
        );
        delta.pid = Some(pid);
        delta.title_hint = Some(format!("{} (进程监听)", agent.label()));
        delta.source = SessionSource::Process;
        state.apply_session_delta(delta);
    }
}

#[cfg(test)]
#[path = "collector_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "perf_load.rs"]
mod perf_load;
