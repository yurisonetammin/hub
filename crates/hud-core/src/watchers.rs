use crate::account_monitor::status;
use crate::agents::{
    self,
    types::{
        FileCursor, ScanContext, ScanOutput, SessionDelta,
        TrackerState,
    },
};
use crate::protocol::{AgentKind, SessionSource, SessionStatus};
use crate::state::HudStateManager;
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

// Declared from within the watcher's file set (rather than lib.rs) so the
// event-driven collector keeps its sources self-contained; resolved relative
// to src/.
#[path = "fs_watch.rs"]
pub mod fs_watch;

pub type ProcessProbeFn = Arc<dyn Fn() -> Vec<(AgentKind, u32, String)> + Send + Sync>;
pub type WslHomesProbeFn = Arc<dyn Fn() -> Vec<PathBuf> + Send + Sync>;

/// Minimum interval between scan passes (agenthub collector spacing).
const SPACING: Duration = Duration::from_secs(2);
/// Interval between stat-only looks over recently active files. These catch writes
/// that fs events miss (long-lived file handles appending below RDCH's radar).
const LOOK: Duration = Duration::from_secs(3);
/// How many recently active files the stat-only look inspects per round.
const LOOK_MAX_FILES: usize = 64;
/// Files modified within this window count as "recently active" for the look.
const LOOK_ACTIVE_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;
/// Full-reconcile interval: a pass runs even with zero fs events.
const RECONCILE: Duration = Duration::from_secs(300);
/// Minimum interval between tracker-blob saves (throttle).
const BLOB_SAVE_EVERY: Duration = Duration::from_secs(10);
/// Process-probe cadence: runs on its own schedule so newly started agents are
/// detected even during quiet periods with no filesystem events.
const PROBE_EVERY: Duration = Duration::from_secs(3);
/// Blob key holding the restore snapshot for everything except file cursors.
const TRACKER_BLOB_KEY: &str = "tracker_state_v1";
/// Cap on restored/persisted `seen_ids` so the blob stays bounded.
const SEEN_IDS_CAP: usize = 20_000;

pub fn build_scan_context(extra_homes: Vec<PathBuf>) -> ScanContext {
    ScanContext::from_env(extra_homes, Utc::now().timestamp_millis())
}

mod checkpoints;
mod families;
mod quotas;
mod title_backfill;
mod title_backfill_eco;
mod title_backfill_extractors;

use checkpoints::{hydrate_checkpoints, save_tracker_blob, stale_active_files, sync_cursors, tracker_map_signature};
use families::{family_affected, scanner_families};
pub use quotas::refresh_account_quotas_now;

pub fn start_watchers(
    state: HudStateManager,
    process_probe: ProcessProbeFn,
    wsl_homes_probe: WslHomesProbeFn,
) {
    let session_state = state.clone();
    let session_wsl = Arc::clone(&wsl_homes_probe);
    tokio::spawn(run_session_collector(
        session_state,
        process_probe,
        session_wsl,
    ));

    let status_state = state.clone();
    tokio::spawn(async move {
        loop {
            let mut checks = tokio::task::JoinSet::new();
            for page in status::STATUS_PAGES {
                checks.spawn_blocking(move || (page.agent, status::check(page)));
            }
            while let Some(result) = checks.join_next().await {
                match result {
                    Ok((agent, Ok(incident))) => status_state.set_service_incident(agent, incident),
                    Ok((agent, Err(()))) => status_state.expire_service_incident(agent),
                    Err(_) => {}
                }
            }
            tokio::time::sleep(status::INTERVAL).await;
        }
    });

    let quota_state = state;
    let quota_wsl = wsl_homes_probe;
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        loop {
            let extra_homes = if quota_state.config().wsl_scan_enabled {
                quota_wsl()
            } else {
                Vec::new()
            };
            let _ = refresh_account_quotas_now(&quota_state, extra_homes).await;
            let active = quota_state.snapshot().sessions.iter().any(|session| session.status == SessionStatus::Running && session.source != SessionSource::Process);
            let interval = if active { 120 } else { 180 };
            let jitter = uuid::Uuid::new_v4().as_bytes()[0] as u64 % 31;
            tokio::time::sleep(Duration::from_secs(interval + jitter)).await;
        }
    });
}

/// Event-driven session collector (agenthub design): native fs events plus a
/// stat-only look over recently active files trigger scan passes; a 300s
/// reconcile guarantees eventual full coverage; checkpoints persist to the
/// SQLite ledger after every pass.
async fn run_session_collector(
    state: HudStateManager,
    process_probe: ProcessProbeFn,
    wsl_homes_probe: WslHomesProbeFn,
) {
    let mut tracker = TrackerState::default();
    hydrate_checkpoints(&state, &mut tracker);
    title_backfill::sync_tracker_meta_to_ledger(&state, &tracker);
    title_backfill::spawn_title_backfill(state.clone(), Arc::clone(&wsl_homes_probe));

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

    // What the ledger already holds: hydrated cursors are exactly DB content.
    let mut saved_cursors: HashMap<PathBuf, FileCursor> = tracker.cursors.clone();
    let mut blob_dirty = false;
    let mut last_blob_save = Instant::now();
    let mut map_signature = tracker_map_signature(&tracker);

    // First pass runs immediately.
    let had_output = scan_once(&state, &mut tracker, &wsl_homes_probe, None);
    probe_processes(&state, &process_probe, Utc::now().timestamp_millis());
    state.prune_and_age_sessions();
    blob_dirty |= had_output;
    blob_dirty |= sync_cursors(&state, &tracker, &mut saved_cursors);

    let mut last_pass = Instant::now();
    let mut last_reconcile = Instant::now();
    let mut last_look = Instant::now();
    let mut last_probe = Instant::now();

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
            for path in stale_active_files(&tracker, LOOK_MAX_FILES) {
                watcher.push_change(path);
            }
        }

        // Process discovery keeps its own 3s cadence: quiet periods without any
        // fs event must not delay newly started agent processes.
        if now.duration_since(last_probe) >= PROBE_EVERY {
            last_probe = now;
            probe_processes(&state, &process_probe, Utc::now().timestamp_millis());
        }

        // Throttled blob persistence, evaluated every wake so it is never
        // postponed by event bursts.
        if blob_dirty && now.duration_since(last_blob_save) >= BLOB_SAVE_EVERY {
            save_tracker_blob(&state, &tracker);
            blob_dirty = false;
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
        let had_output = scan_once(&state, &mut tracker, &wsl_homes_probe, changed.as_ref());
        state.prune_and_age_sessions();
        last_pass = Instant::now();
        if reconcile_due {
            last_reconcile = last_pass;
        }

        // Checkpoint diffs: cursors are saved individually (only what changed),
        // the tracker blob is throttled by BLOB_SAVE_EVERY above.
        blob_dirty |= had_output;
        blob_dirty |= sync_cursors(&state, &tracker, &mut saved_cursors);
        let signature = tracker_map_signature(&tracker);
        if signature != map_signature {
            blob_dirty = true;
            map_signature = signature;
        }
    }
}

/// Restores persisted checkpoints into the tracker: file cursors from the ledger
/// plus the tracker blob (session_meta / seen_ids / custom_kv / cumulative_tokens).
/// Hydrated cursors mean unchanged files produce zero new lines on the next pass;
/// recent sessions themselves are already restored from the DB by HudStateManager.
fn scan_once(
    state: &HudStateManager,
    tracker: &mut TrackerState,
    wsl_homes_probe: &WslHomesProbeFn,
    changed: Option<&HashSet<PathBuf>>,
) -> bool {
    let extra_homes = if state.config().wsl_scan_enabled {
        wsl_homes_probe()
    } else {
        Vec::new()
    };
    let ctx = build_scan_context(extra_homes);
    let families = scanner_families(&ctx);
    let mut combined = ScanOutput::default();

    let due = |family: &str| -> bool {
        changed.is_none_or(|set| family_affected(family, set, &families))
    };
    if due("codex") {
        combined.extend(agents::codex::scan(&ctx, tracker));
    }
    if due("gemini") {
        combined.extend(agents::antigravity::scan(&ctx, tracker));
    }
    if due("workbuddy") {
        combined.extend(agents::workbuddy::scan(&ctx, tracker));
    }
    if due("claude") {
        combined.extend(agents::claude::scan(&ctx, tracker));
    }
    if due("cursor") {
        combined.extend(agents::cursor::scan(&ctx, tracker));
    }
    if due("opencode") {
        combined.extend(agents::opencode::scan(&ctx, tracker));
    }
    if due("gemini") {
        combined.extend(agents::gemini_cli::scan(&ctx, tracker));
    }
    // eco spans ~17 sub-agents with scattered data dirs; it stays always-on and
    // relies on per-file cursors to make unchanged files cheap.
    combined.extend(agents::eco::scan(&ctx, tracker));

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
fn probe_processes(state: &HudStateManager, process_probe: &ProcessProbeFn, now_ms: i64) {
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
mod tests {
    use super::*;
    use crate::agents::types::SessionMeta;
    use checkpoints::restore_tracker_blob;
    use crate::protocol::DEFAULT_PIPE_NAME;
    use std::fs;
    use std::time::UNIX_EPOCH;

    #[tokio::test]
    async fn refresh_account_quotas_updates_snapshot() {
        let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
        let list = refresh_account_quotas_now(&mgr, Vec::new()).await;
        assert_eq!(mgr.snapshot().accounts.len(), list.len());
    }

    #[test]
    fn tracker_blob_round_trips_through_ledger() {
        let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
        let mut tracker = TrackerState::default();
        tracker.session_meta.insert(
            "session-1".into(),
            SessionMeta {
                cwd: Some("C:\\work".into()),
                model: Some("glm-4.6".into()),
                ..Default::default()
            },
        );
        tracker.seen_ids.insert("usage-key-1".into());
        tracker.custom_kv.insert("provider".into(), "zhipu".into());
        tracker
            .cumulative_tokens
            .insert("session-1".into(), (10, 20, 30, 40, 50));
        save_tracker_blob(&mgr, &tracker);

        let json = mgr
            .ledger_load_blob(TRACKER_BLOB_KEY)
            .expect("blob should be persisted");
        let mut restored = TrackerState::default();
        assert!(restore_tracker_blob(&json, &mut restored));
        let meta = restored.session_meta.get("session-1").expect("meta");
        assert_eq!(meta.cwd.as_deref(), Some("C:\\work"));
        assert_eq!(meta.model.as_deref(), Some("glm-4.6"));
        assert!(restored.seen_ids.contains("usage-key-1"));
        assert_eq!(
            restored.custom_kv.get("provider").map(String::as_str),
            Some("zhipu")
        );
        assert_eq!(
            restored.cumulative_tokens.get("session-1"),
            Some(&(10, 20, 30, 40, 50))
        );
    }

    #[test]
    fn restore_tracker_blob_rejects_garbage() {
        let mut tracker = TrackerState::default();
        tracker.seen_ids.insert("keep-me".into());
        assert!(!restore_tracker_blob("not json {", &mut tracker));
        assert!(tracker.seen_ids.contains("keep-me"));
    }

    #[test]
    fn sync_cursors_saves_only_changed_entries() {
        let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
        let path = PathBuf::from("C:\\fake\\session.jsonl");
        let mut tracker = TrackerState::default();
        tracker.cursors.insert(
            path.clone(),
            FileCursor {
                byte_offset: 10,
                line_no: 2,
                file_size: 10,
                modified_ms: 123,
                file_id: None,
            },
        );

        let mut saved: HashMap<PathBuf, FileCursor> = HashMap::new();
        assert!(sync_cursors(&mgr, &tracker, &mut saved));
        // Unchanged cursors produce no second write.
        assert!(!sync_cursors(&mgr, &tracker, &mut saved));
        // The ledger round-trips the cursor.
        let loaded = mgr.ledger_load_cursors();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].0, path);
        assert_eq!(loaded[0].1.byte_offset, 10);

        // A changed cursor is diffed and re-saved.
        tracker.cursors.insert(
            path.clone(),
            FileCursor {
                byte_offset: 20,
                line_no: 3,
                file_size: 20,
                modified_ms: 456,
                file_id: None,
            },
        );
        assert!(sync_cursors(&mgr, &tracker, &mut saved));
        let loaded = mgr.ledger_load_cursors();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].1.byte_offset, 20);
        assert_eq!(loaded[0].1.modified_ms, 456);
    }

    #[test]
    fn stale_active_files_flags_recent_growth_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("session.jsonl");
        fs::write(&file, b"hello").expect("write");
        let meta = fs::metadata(&file).expect("meta");
        let mtime_ms = meta
            .modified()
            .expect("mtime")
            .duration_since(UNIX_EPOCH)
            .expect("epoch")
            .as_millis() as i64;
        let now_ms = Utc::now().timestamp_millis();

        let mut tracker = TrackerState::default();
        tracker.cursors.insert(
            file.clone(),
            FileCursor {
                file_size: 5,
                modified_ms: mtime_ms,
                ..Default::default()
            },
        );
        // Old file (25h ago) is outside the look window even if it changed.
        let stale = dir.path().join("old.jsonl");
        fs::write(&stale, b"stale data").expect("write");
        tracker.cursors.insert(
            stale.clone(),
            FileCursor {
                file_size: 10,
                modified_ms: now_ms - 25 * 60 * 60 * 1000,
                ..Default::default()
            },
        );
        assert!(stale_active_files(&tracker, 64).is_empty());

        // Growing the file makes the recent cursor differ.
        fs::write(&file, b"hello world").expect("grow");
        let hits = stale_active_files(&tracker, 64);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0], file);
    }
}
