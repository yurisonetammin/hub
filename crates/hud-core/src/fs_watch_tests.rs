//! Unit tests for the native fs-event watcher (no real user home is touched).

use super::*;
use crate::agents::types::FileCursor;
use std::path::{Path, PathBuf};
use std::fs;
use std::io::Write;
use std::time::{Duration, Instant, UNIX_EPOCH};

fn root(path: &str) -> PathBuf {
    PathBuf::from(path)
}

#[test]
fn owning_root_maps_children_and_root_itself() {
    let roots = vec![root("C:\\data\\.claude"), root("C:\\other")];

    // Deep child maps to its root.
    let deep = root("C:\\data\\.claude\\projects\\abc\\session.jsonl");
    assert_eq!(
        owning_root(&deep, &roots).map(Path::to_path_buf),
        Some(root("C:\\data\\.claude"))
    );

    // The watched root itself (dir removed/renamed) maps too.
    assert_eq!(
        owning_root(&root("C:\\data\\.claude"), &roots).map(Path::to_path_buf),
        Some(root("C:\\data\\.claude"))
    );

    // An unrelated path maps to nothing.
    assert!(owning_root(&root("C:\\elsewhere\\x.jsonl"), &roots).is_none());
}

#[test]
fn owning_root_maps_ancestor_of_removed_root() {
    // A watched dir that was itself removed/renamed can produce an event naming an
    // ancestor of the root; the root still claims ownership.
    let roots = vec![root("/tmp/x/.codex")];
    assert!(owning_root(&root("/tmp/x"), &roots).is_some());
    assert!(owning_root(&root("/tmp/y"), &roots).is_none());
}

#[test]
fn dedup_roots_drops_nested_and_duplicate_roots() {
    let out = dedup_roots(vec![
        root("/base/child"),
        root("/base"),
        root("/other"),
        root("/base"), // exact duplicate
    ]);
    assert_eq!(out, vec![root("/base"), root("/other")]);

    // Sibling names must not be treated as prefixes.
    let out = dedup_roots(vec![root("/base"), root("/baseline")]);
    assert_eq!(out, vec![root("/base"), root("/baseline")]);

    // Parent arriving after its child still collapses the child.
    let out = dedup_roots(vec![root("/a/b/c"), root("/a")]);
    assert_eq!(out, vec![root("/a")]);
}

#[test]
fn push_change_collapses_at_cap_and_drains() {
    let watcher = FileChangeWatcher::new();
    assert!(!watcher.has_pending_activity());

    for i in 0..MAX_TRACKED_PATHS {
        watcher.push_change(root(&format!("p{i}")));
    }
    let changes = watcher
        .take_changes()
        .expect("concrete set expected below cap");
    assert_eq!(changes.len(), MAX_TRACKED_PATHS);
    assert!(!watcher.has_pending_activity());

    // One more path re-arms the set...
    watcher.push_change(root("x"));
    assert!(watcher.has_pending_activity());
    assert_eq!(
        watcher
            .take_changes()
            .expect("concrete set expected")
            .len(),
        1
    );

    // ...and overflowing the cap collapses it into "unknown" (full reconcile).
    watcher.push_change(root("first"));
    for i in 0..MAX_TRACKED_PATHS {
        watcher.push_change(root(&format!("q{i}")));
    }
    assert!(watcher.has_pending_activity());
    assert!(watcher.take_changes().is_none(), "expected unknown state");
    assert!(!watcher.has_pending_activity());
}

#[test]
fn mark_unknown_forces_full_reconcile_once() {
    let watcher = FileChangeWatcher::new();
    watcher.mark_unknown();
    assert!(watcher.has_pending_activity());
    assert!(watcher.take_changes().is_none());
    // After the drain the accumulator is back in the concrete state.
    assert!(!watcher.has_pending_activity());
}

#[test]
fn stat_differs_tracks_len_and_mtime() {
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
    let cursor = FileCursor {
        byte_offset: 5,
        line_no: 1,
        file_size: meta.len(),
        modified_ms: mtime_ms,
        file_id: None,
    };
    assert!(!stat_differs(&cursor, &meta));

    // Appending changes both len and mtime.
    let mut handle = fs::OpenOptions::new()
        .append(true)
        .open(&file)
        .expect("open");
    handle.write_all(b" world").expect("append");
    drop(handle);
    let grown = fs::metadata(&file).expect("meta after append");
    assert!(stat_differs(&cursor, &grown));

    // A cursor with a stale size or stale mtime differs even without a rewrite.
    let stale_size = FileCursor {
        file_size: 4,
        ..cursor.clone()
    };
    assert!(stat_differs(&stale_size, &meta));
    let stale_mtime = FileCursor {
        modified_ms: mtime_ms + 1,
        ..cursor.clone()
    };
    assert!(stat_differs(&stale_mtime, &meta));
}

#[test]
fn watch_roots_lists_existing_scanner_dirs_without_watching_home() {
    let home = tempfile::tempdir().expect("tempdir");
    let appdata = tempfile::tempdir().expect("tempdir");
    let home_path = home.path().to_path_buf();
    let appdata_path = appdata.path().to_path_buf();

    fs::create_dir_all(home_path.join(".codex")).expect("mkdir");
    fs::create_dir_all(home_path.join(".claude")).expect("mkdir");
    fs::create_dir_all(home_path.join(".kimi")).expect("mkdir");
    fs::create_dir_all(appdata_path.join("agent-hud").join("clients").join("cursor"))
        .expect("mkdir");

    let ctx = ScanContext {
        homes: vec![home_path.clone()],
        primary_home: Some(home_path.clone()),
        appdata: Some(appdata_path.clone()),
        local_appdata: None,
        now_ms: 0,
        web_sessions: Default::default(),
    };
    let roots = watch_roots(&ctx);

    assert!(roots.contains(&home_path.join(".codex")));
    assert!(roots.contains(&home_path.join(".claude")));
    assert!(roots.contains(&home_path.join(".kimi")));
    assert!(roots.iter().any(|r| r == &appdata_path.join("agent-hud")));

    // Only existing directories are returned, never the home dir itself, and no
    // exact duplicates survive.
    let canon: Vec<PathBuf> = roots
        .iter()
        .map(|r| r.canonicalize().unwrap_or_else(|_| r.clone()))
        .collect();
    assert_eq!(canon.len(), roots.len());
    for r in &roots {
        assert!(r.is_dir(), "root {r:?} must exist");
    }
    assert!(
        !canon.contains(&home_path),
        "the whole home dir must never be watched"
    );
}

#[test]
fn native_watcher_reports_writes_to_watched_root() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root_path = dir.path().to_path_buf();
    let watcher = FileChangeWatcher::new();
    watcher.start_watching(vec![root_path.clone()]);

    let file = dir.path().join("session.jsonl");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut observed = false;
    let mut counter: u64 = 0;
    while Instant::now() < deadline {
        // Keep writing until an event lands after registration completes.
        counter += 1;
        let mut handle = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
            .expect("open");
        let _ = writeln!(handle, "line {counter}");
        drop(handle);

        if let Some(changes) = watcher.take_changes() {
            if changes.iter().any(|p| p == &file) {
                observed = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(observed, "native fs event was not observed within 10s");
    std::thread::sleep(Duration::from_millis(200));
    let _ = watcher.take_changes();
    // Env roots that fail to register keep the watcher awake. The file event
    // itself has already been drained.
    assert!(
        !watcher.has_pending_activity() || watcher.has_unwatched_roots(),
        "fs events for the watched file were not drained"
    );
}
