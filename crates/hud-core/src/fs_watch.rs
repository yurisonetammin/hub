//! Event-driven filesystem watching for the session collector (agenthub-style).
//!
//! Native fs events (`notify::recommended_watcher`, backed by ReadDirectoryChangesW
//! on Windows / inotify on Linux) accumulate changed paths into a shared set that
//! the collector loop drains. No debouncing happens here: the collector loop applies
//! its own 2s spacing between scan passes.
//!
//! The accumulator uses `Option<HashSet<PathBuf>>` as its state:
//! - `Some(set)` — concrete changed paths seen since the last drain (capped at
//!   [`MAX_TRACKED_PATHS`], beyond which the state collapses to `None`).
//! - `None` — "unknown": too many paths (or a watcher error) were seen, so the next
//!   pass must be a full reconcile. This keeps memory bounded under directory churn.
//!
//! Event delivery can never be fully trusted (long-lived file handles, WSL paths,
//! network drives, missed renames), so the collector additionally runs a stat-only
//! "look" over recently active files and a 300s full reconcile; see `watchers.rs`.

use crate::agents::types::ScanContext;
use notify::{Event, EventKind, RecursiveMode, RecommendedWatcher, Watcher};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

/// Cap on accumulated changed paths before the set collapses to "unknown".
pub const MAX_TRACKED_PATHS: usize = 10_000;

/// Backoff bounds for retrying failed watch registrations.
const RETRY_INITIAL: Duration = Duration::from_secs(5);
const RETRY_MAX: Duration = Duration::from_secs(300);

/// Shared accumulator of filesystem change notifications.
struct ChangeAccumulator {
    /// `None` = unknown (full reconcile); `Some(set)` = concrete changed paths.
    changed: Mutex<Option<HashSet<PathBuf>>>,
    waker: Arc<Notify>,
    /// True while some root exists but its watch registration failed; the collector
    /// re-reads those roots on every pass regardless of events.
    has_unwatched: AtomicBool,
    /// True after a watcher-stream error; the watch thread re-registers everything.
    degraded: AtomicBool,
}

impl ChangeAccumulator {
    fn new() -> Self {
        Self {
            changed: Mutex::new(Some(HashSet::new())),
            waker: Arc::new(Notify::new()),
            has_unwatched: AtomicBool::new(false),
            degraded: AtomicBool::new(false),
        }
    }

    /// Records one changed path. Collapses to "unknown" once the set is full.
    fn push_change(&self, path: PathBuf) {
        let collapse = {
            let mut guard = self.changed.lock().expect("fs-watch mutex poisoned");
            match guard.as_mut() {
                None => false, // already unknown; nothing left to accumulate
                Some(set) => {
                    if set.len() >= MAX_TRACKED_PATHS {
                        true
                    } else {
                        set.insert(path);
                        false
                    }
                }
            }
        };
        if collapse {
            *self.changed.lock().expect("fs-watch mutex poisoned") = None;
        }
        self.wake();
    }

    /// Marks the change set as unknown, forcing the next pass to reconcile fully.
    fn mark_unknown(&self) {
        *self.changed.lock().expect("fs-watch mutex poisoned") = None;
    }

    fn mark_degraded(&self) {
        self.degraded.store(true, Ordering::Relaxed);
    }

    fn take_degraded(&self) -> bool {
        self.degraded.swap(false, Ordering::Relaxed)
    }

    fn set_has_unwatched(&self, value: bool) {
        self.has_unwatched.store(value, Ordering::Relaxed);
    }

    fn wake(&self) {
        // `notify_one` coalesces bursts into a single permit while nobody waits.
        self.waker.notify_one();
    }
}

/// Handle handed to the collector loop: drains change events and wakes the loop.
#[derive(Clone)]
pub struct FileChangeWatcher {
    acc: Arc<ChangeAccumulator>,
}

impl Default for FileChangeWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl FileChangeWatcher {
    pub fn new() -> Self {
        Self {
            acc: Arc::new(ChangeAccumulator::new()),
        }
    }

    /// Tokio waker the collector loop selects on.
    pub fn waker(&self) -> Arc<Notify> {
        Arc::clone(&self.acc.waker)
    }

    /// True when the next pass should run because of fs activity: concrete changed
    /// paths are pending, the change set collapsed to "unknown", or some watched
    /// root is missing its registration (those roots are re-read every pass).
    pub fn has_pending_activity(&self) -> bool {
        self.has_unwatched_roots() || {
            let guard = self.acc.changed.lock().expect("fs-watch mutex poisoned");
            match &*guard {
                None => true,
                Some(set) => !set.is_empty(),
            }
        }
    }

    /// True while any root failed (or is missing) its watch registration.
    pub fn has_unwatched_roots(&self) -> bool {
        self.acc.has_unwatched.load(Ordering::Relaxed)
    }

    /// Drains the accumulated changes, returning `None` when a full reconcile is
    /// required. Leaves the accumulator in the empty `Some(_)` state.
    pub fn take_changes(&self) -> Option<HashSet<PathBuf>> {
        let mut guard = self.acc.changed.lock().expect("fs-watch mutex poisoned");
        guard.replace(HashSet::new())
    }

    /// Records a change detected outside the native watcher (stat-look hits, tests).
    pub fn push_change(&self, path: PathBuf) {
        self.acc.push_change(path);
    }

    /// Forces the next pass to be a full reconcile.
    pub fn mark_unknown(&self) {
        self.acc.mark_unknown();
    }

    /// Spawns the native watch thread. It registers `initial_roots` (already
    /// discovered for the current context, including WSL homes) and keeps
    /// re-discovering env-derived roots with capped exponential backoff.
    pub fn start_watching(&self, initial_roots: Vec<PathBuf>) {
        let acc = Arc::clone(&self.acc);
        std::thread::Builder::new()
            .name("hud-fs-watch".into())
            .spawn(move || run_watch_thread(acc, initial_roots))
            .expect("failed to spawn fs-watch thread");
    }
}

/// notify callback: skip access events, map each path onto a watched root and
/// accumulate it. Errors degrade the watcher (full reconcile + re-registration).
#[path = "fs_watch/paths.rs"]
mod paths;

#[path = "fs_watch/roots.rs"]
mod roots;

pub use paths::{canonical_key, dedup_roots, owning_root, stat_differs};

pub(crate) use roots::opencode_data_roots;
pub use roots::watch_roots;

/// Lists the top-level directories the session scanners read, for watch registration.
///
/// Reuses the scanners' own public discovery helpers where available
/// (`claude::discover_config_dirs`, `codex::providers::discover_codex_homes`,
/// `antigravity::gemini_roots`) and otherwise mirrors the roots grep'd from the
/// scanners. Only existing directories are returned; nested duplicates are dropped;
/// whole home directories are never watched.


fn handle_notify_result(
    result: Result<Event, notify::Error>,
    acc: &ChangeAccumulator,
    watched_roots: &Mutex<Vec<PathBuf>>,
) {
    match result {
        Ok(event) => {
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            let roots = watched_roots.lock().expect("fs-watch mutex poisoned");
            let mut mapped = false;
            for path in event.paths {
                if owning_root(&path, &roots).is_some() {
                    acc.push_change(path);
                    mapped = true;
                }
            }
            if mapped {
                acc.wake();
            }
        }
        Err(_) => {
            acc.mark_unknown();
            acc.mark_degraded();
            acc.wake();
        }
    }
}

/// Maps an event path to its owning watched root. `path.starts_with(root)` covers
/// events inside the root and the root itself; `root.starts_with(path)` covers the
/// case where a watched directory was itself removed or renamed (the event names an
/// ancestor of the root).
/// Watch-thread body: registers roots, retries failures with capped exponential
/// backoff, and periodically re-discovers roots that appeared after startup.
fn run_watch_thread(acc: Arc<ChangeAccumulator>, initial_roots: Vec<PathBuf>) {
    let watched_roots: Arc<Mutex<Vec<PathBuf>>> = Arc::new(Mutex::new(Vec::new()));
    let mut watcher: Option<RecommendedWatcher> = None;
    let mut registered: HashSet<PathBuf> = HashSet::new(); // canonical keys
    let mut backoff = RETRY_INITIAL;

    loop {
        if acc.take_degraded() {
            // The notification stream errored (e.g. a watched dir vanished): drop
            // the watcher and re-register everything from scratch.
            watcher = None;
            registered.clear();
            watched_roots
                .lock()
                .expect("fs-watch mutex poisoned")
                .clear();
        }

        if watcher.is_none() {
            let acc_for_cb = Arc::clone(&acc);
            let roots_for_cb = Arc::clone(&watched_roots);
            match notify::recommended_watcher(move |result| {
                handle_notify_result(result, &acc_for_cb, &roots_for_cb);
            }) {
                Ok(w) => watcher = Some(w),
                Err(err) => {
                    tracing::warn!(error = %err, "failed to create native fs watcher");
                }
            }
        }

        // Re-derive the root set: startup roots (incl. WSL homes) plus env-based
        // rediscovery, so dirs that appear later get watched without a restart.
        let mut roots = initial_roots.clone();
        roots.extend(watch_roots(&ScanContext::from_env(Vec::new(), 0)));

        let mut pending = 0usize;
        let mut missing_watcher = watcher.is_none();
        for root in dedup_roots(roots) {
            if !root.is_dir() {
                continue; // not yet present; re-discovered on a later pass
            }
            let key = canonical_key(&root);
            if registered.contains(&key) {
                continue;
            }
            let Some(w) = watcher.as_mut() else {
                missing_watcher = true;
                break;
            };
            match w.watch(&root, RecursiveMode::Recursive) {
                Ok(()) => {
                    registered.insert(key);
                    watched_roots
                        .lock()
                        .expect("fs-watch mutex poisoned")
                        .push(root.clone());
                    tracing::debug!(root = %root.display(), "fs watch registered");
                }
                Err(err) => {
                    pending += 1;
                    tracing::warn!(root = %root.display(), error = %err, "fs watch registration failed");
                }
            }
        }

        let unwatched = missing_watcher || pending > 0;
        acc.set_has_unwatched(unwatched);
        if unwatched {
            std::thread::sleep(backoff);
            backoff = backoff.saturating_mul(2).min(RETRY_MAX);
        } else {
            backoff = RETRY_INITIAL;
            // Everything is watched; wait before the next re-discovery sweep.
            std::thread::sleep(RETRY_MAX);
        }
    }
}

#[cfg(test)]
#[path = "fs_watch_tests.rs"]
mod tests;
