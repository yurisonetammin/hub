//! Collector behaviour under the synthetic mixed load: deterministic, no
//! timing, everything inside temporary directories (no real client sessions).
use super::{stale_active_files, CollectorCore, LOOK_MAX_FILES};
use super::perf_load::{pass_gated, Load};
use crate::agents::types::FileCursor;
use crate::protocol::DEFAULT_PIPE_NAME;
use crate::state::HudStateManager;
use crate::watchers::fs_watch::FileChangeWatcher;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

fn manager() -> HudStateManager {
    HudStateManager::new(None, None, DEFAULT_PIPE_NAME)
}

fn scan(core: &mut CollectorCore, load: &Load, changed: Option<&HashSet<PathBuf>>) -> bool {
    core.pass_synthetic(|tracker| pass_gated(load, tracker, changed))
}

/// Rewritten-without-yield files must not push a working session out of the
/// look (agenthub 61701569): with the old ranking (every recent file by its
/// last write) a flood rewritten after the session's last growth fills the
/// 64 slots; the activity bookkeeping excludes them and the session stays.
#[test]
fn rewritten_files_do_not_push_a_working_session_out_of_the_look() {
    let dir = tempfile::tempdir().expect("temp root");
    let load = Load::build(dir.path(), 65, 0);
    let mgr = manager();
    let mut core = CollectorCore::hydrate(&mgr);
    scan(&mut core, &load, None);
    assert_eq!(core.tracker.cursors.len(), 66);

    // One bulk rewrite wave: same content, fresh mtimes, fs events fired.
    // The pause keeps the rewrites' truncated millisecond stamps clear of the
    // ones the cold pass recorded.
    let watcher = FileChangeWatcher::new();
    std::thread::sleep(std::time::Duration::from_millis(20));
    load.rewrite_flood(&watcher);
    scan(&mut core, &load, watcher.take_changes().as_ref());
    assert_eq!(core.churn.len(), 65, "rewritten transcripts yield nothing");

    // The session at work appends silently.
    load.append_active(1);

    // The old ranking drowns it; the new one keeps it.
    let old = stale_active_files(&core.tracker, &HashMap::new(), &HashSet::new(), LOOK_MAX_FILES);
    assert!(
        !old.contains(&load.active),
        "old ranking must drown the session (flood rewritten after its last growth)"
    );
    let hits = stale_active_files(&core.tracker, &core.activity, &core.churn, LOOK_MAX_FILES);
    assert!(hits.contains(&load.active), "the session at work stays looked at");

    // The look's event is consumed on the next pass and the cursor catches up.
    let mut changed = HashSet::new();
    changed.insert(load.active.clone());
    scan(&mut core, &load, Some(&changed));
    assert!(load.active_caught_up(&core.tracker), "the append was read");
}

/// Under the continuing mixed load the silent appends are noticed within a
/// bounded number of look rounds, wave after wave.
#[test]
fn mixed_load_notices_the_working_session_within_bounded_rounds() {
    let dir = tempfile::tempdir().expect("temp root");
    let load = Load::build(dir.path(), 100, 0);
    let mgr = manager();
    let mut core = CollectorCore::hydrate(&mgr);
    let watcher = FileChangeWatcher::new();
    scan(&mut core, &load, None);
    std::thread::sleep(std::time::Duration::from_millis(20));
    load.rewrite_flood(&watcher);
    scan(&mut core, &load, watcher.take_changes().as_ref());

    for wave in 0..3u64 {
        load.rewrite_flood(&watcher);
        scan(&mut core, &load, watcher.take_changes().as_ref());
        load.append_active(wave);
        let mut rounds = 0;
        loop {
            let hits = stale_active_files(&core.tracker, &core.activity, &core.churn, LOOK_MAX_FILES);
            rounds += 1;
            assert!(
                rounds <= 3,
                "the session at work must be noticed within 3 look rounds"
            );
            if hits.contains(&load.active) {
                let mut changed = HashSet::new();
                changed.insert(load.active.clone());
                scan(&mut core, &load, Some(&changed));
                break;
            }
        }
        assert!(load.active_caught_up(&core.tracker), "wave {wave} was read");
    }
}

/// A file marked as churn reverts the moment it yields content again.
#[test]
fn churn_reverts_when_the_file_grows_again() {
    let dir = tempfile::tempdir().expect("temp root");
    let load = Load::build(dir.path(), 5, 0);
    let mgr = manager();
    let mut core = CollectorCore::hydrate(&mgr);
    let watcher = FileChangeWatcher::new();
    scan(&mut core, &load, None);
    load.rewrite_flood(&watcher);
    scan(&mut core, &load, watcher.take_changes().as_ref());
    assert_eq!(core.churn.len(), 5);

    // One flood transcript receives a real new line.
    let grown = load.flood[0].clone();
    let mut file = fs::OpenOptions::new().append(true).open(&grown).expect("open");
    use std::io::Write;
    writeln!(file, r#"{{"type":"GENERIC","text":"a real turn"}}"#).expect("append");
    drop(file);
    let mut changed = HashSet::new();
    changed.insert(grown.clone());
    scan(&mut core, &load, Some(&changed));
    assert_eq!(core.churn.len(), 4, "the productive file left the churn set");
    assert!(core.activity.contains_key(&grown));

    // Another silent append: the look must surface it (the cursor is current
    // until then, so it cannot differ on disk).
    let mut file = fs::OpenOptions::new().append(true).open(&grown).expect("open");
    writeln!(file, r#"{{"type":"GENERIC","text":"another real turn"}}"#).expect("append");
    drop(file);
    let hits = stale_active_files(&core.tracker, &core.activity, &core.churn, LOOK_MAX_FILES);
    assert!(hits.contains(&grown), "the reverted file is looked at again");
}

/// Deleting and recreating the working session still surfaces its content.
#[test]
fn delete_and_recreate_of_the_working_session_still_surfaces() {
    let dir = tempfile::tempdir().expect("temp root");
    let load = Load::build(dir.path(), 5, 0);
    let mgr = manager();
    let mut core = CollectorCore::hydrate(&mgr);
    let watcher = FileChangeWatcher::new();
    scan(&mut core, &load, None);
    load.rewrite_flood(&watcher);
    scan(&mut core, &load, watcher.take_changes().as_ref());

    fs::remove_file(&load.active).expect("remove");
    let mut changed = HashSet::new();
    changed.insert(load.active.clone());
    scan(&mut core, &load, Some(&changed));
    assert!(
        core.tracker.cursors.contains_key(&load.active),
        "as before, a deleted file's cursor persists until a read resets it"
    );

    // Recreated from scratch: the shorter file resets the cursor and a fresh
    // read consumes it, and it is looked at again.
    fs::write(&load.active, format!("{}\n", "x")).expect("recreate");
    load.append_active(7);
    scan(&mut core, &load, Some(&changed));
    assert!(load.active_caught_up(&core.tracker), "the recreated file was read");
    load.append_active(8);
    let hits = stale_active_files(&core.tracker, &core.activity, &core.churn, LOOK_MAX_FILES);
    assert!(hits.contains(&load.active));
}

/// A restart hydrates cursors from the ledger without pre-marking anything as
/// churn, so the first pass re-establishes activity and the look works.
#[test]
fn restart_hydrates_cursors_and_rebuilds_activity() {
    let dir = tempfile::tempdir().expect("temp root");
    let load = Load::build(dir.path(), 5, 0);
    let mgr = manager();
    let mut core = CollectorCore::hydrate(&mgr);
    let watcher = FileChangeWatcher::new();
    scan(&mut core, &load, None);
    load.rewrite_flood(&watcher);
    scan(&mut core, &load, watcher.take_changes().as_ref());
    let cursors: Vec<(PathBuf, FileCursor)> = core.tracker.cursors.iter().map(|(path, cursor)| (path.clone(), cursor.clone())).collect();
    mgr.ledger_save_cursors(&cursors);

    // Restart: a fresh core over the same ledger.
    let mut core = CollectorCore::hydrate(&mgr);
    assert_eq!(core.tracker.cursors.len(), 6);
    assert!(core.churn.is_empty(), "a restart must not pre-mark churn");
    assert!(core.activity.is_empty());
    load.append_active(3);
    scan(&mut core, &load, None);
    assert!(load.active_caught_up(&core.tracker));
    load.append_active(4);
    let hits = stale_active_files(&core.tracker, &core.activity, &core.churn, LOOK_MAX_FILES);
    assert!(hits.contains(&load.active), "the working session is looked at after restart");
}

/// A bulk append with fs events is fully consumed by bounded passes.
#[test]
fn bulk_scan_catches_up_in_bounded_passes() {
    let dir = tempfile::tempdir().expect("temp root");
    let load = Load::build(dir.path(), 10, 40);
    let mgr = manager();
    let mut core = CollectorCore::hydrate(&mgr);
    let watcher = FileChangeWatcher::new();
    scan(&mut core, &load, None);
    load.rewrite_flood(&watcher);
    scan(&mut core, &load, watcher.take_changes().as_ref());

    load.append_bulk(&watcher);
    let mut passes = 0;
    while !load.bulk_caught_up(&core.tracker) {
        passes += 1;
        assert!(passes <= 5, "the bulk scan must catch up in bounded passes");
        scan(&mut core, &load, watcher.take_changes().as_ref());
    }
    assert_eq!(passes, 1, "one pass consumes the whole bulk append");
}

#[test]
fn debug_churn_marking() {
    let dir = tempfile::tempdir().expect("temp root");
    let load = Load::build(dir.path(), 15, 0);
    let mgr = manager();
    let mut core = CollectorCore::hydrate(&mgr);
    scan(&mut core, &load, None);
    let watcher = FileChangeWatcher::new();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let before: Vec<(i64, u64, u64)> = load
        .flood
        .iter()
        .map(|p| {
            let c = core.tracker.cursors.get(p).unwrap();
            (c.modified_ms, c.byte_offset, c.file_size)
        })
        .collect();
    load.rewrite_flood(&watcher);
    scan(&mut core, &load, watcher.take_changes().as_ref());
    for ((index, path), (old_ms, old_off, old_size)) in load.flood.iter().enumerate().zip(&before) {
        let c = core.tracker.cursors.get(path).unwrap();
        eprintln!(
            "post {index} ms {} -> {} off {old_off} -> {} size {old_size} -> {} churn {}",
            old_ms, c.modified_ms, c.byte_offset, c.file_size, core.churn.contains(path)
        );
    }
    eprintln!("churn len {}", core.churn.len());
}
