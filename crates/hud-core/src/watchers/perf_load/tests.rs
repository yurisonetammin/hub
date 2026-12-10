//! Ignored timing entries over the synthetic load. Run with
//!   cargo test -p hud-core perf_ --locked --ignored -- --nocapture
//! The metrics are asserted, not printed: a run that misses silent appends or
//! takes unbounded rounds to notice them fails.
use super::fixture::{Load, BULK_FILES, FLOOD_FILES, WAVES};
use super::harness::{median, report, run_mode};
use super::scan::pass_gated;
use crate::protocol::DEFAULT_PIPE_NAME;
use crate::state::HudStateManager;
use crate::watchers::collector::CollectorCore;
use crate::watchers::fs_watch::FileChangeWatcher;
use std::time::Instant;
use tempfile::TempDir;

/// A session that keeps appending without fs events must be picked up within
/// this many look rounds: 121 ranked candidates over the 48 rotating slots is
/// 3 rounds, with headroom for the reserved head and for a pass in between.
const LOOK_ROUNDS_BOUND: u32 = 6;
/// The last batch (every append still pending when the waves end) must be
/// caught up within this many milliseconds.
const TAIL_BOUND_MS: u128 = 20_000;

/// Timing entry point. `before` reproduces the old look ranking by clearing the
/// activity/churn bookkeeping and taking the head of the ranking only; `after`
/// keeps the bookkeeping and the reserved/rotating roster. Three runs each;
/// compare medians.
#[test]
#[ignore = "timing harness over synthetic load; run manually"]
fn perf_mixed_load() {
    for mode in ["before", "after"] {
        for run in 1..=3 {
            let numbers = run_mode(mode, WAVES);
            report(mode, run, &numbers);
            if mode == "before" {
                // The reproduction must stay a reproduction: with the pre-fix
                // ranking the working session never receives a look slot.
                assert!(
                    numbers.missed() > 0,
                    "before run {run}: the legacy ranking is expected to miss silent appends"
                );
                continue;
            }
            assert_eq!(
                numbers.missed(),
                0,
                "after run {run}: every silent append must eventually be read"
            );
            assert!(
                numbers.max_notice_looks() <= LOOK_ROUNDS_BOUND,
                "after run {run}: a continuously written session must be noticed within {LOOK_ROUNDS_BOUND} look rounds, took {}",
                numbers.max_notice_looks()
            );
            assert!(
                numbers.tail_ms <= TAIL_BOUND_MS,
                "after run {run}: the last batch must catch up within {TAIL_BOUND_MS} ms, took {} ms",
                numbers.tail_ms
            );
        }
    }
}

/// Bulk catch-up: a one-shot bulk append with fs events must be fully consumed
/// by bounded passes; the cold start cost is printed for the record.
#[test]
#[ignore = "timing harness over synthetic load; run manually"]
fn perf_bulk_catch_up() {
    let dir = TempDir::new().expect("temp root");
    let load = Load::build(dir.path(), FLOOD_FILES, BULK_FILES);
    let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
    let mut core = CollectorCore::hydrate(&mgr);
    let watcher = FileChangeWatcher::new();
    let cold_begin = Instant::now();
    core.pass_synthetic(|tracker| pass_gated(&load, tracker, None));
    let cold_ms = cold_begin.elapsed().as_millis();
    load.rewrite_flood(&watcher);
    core.pass_synthetic(|tracker| pass_gated(&load, tracker, watcher.take_changes().as_ref()));
    load.append_bulk(&watcher);
    let begin = Instant::now();
    let mut passes = 0;
    let mut pass_ms = Vec::new();
    while !load.bulk_caught_up(&core.tracker) && passes < 20 {
        let changed = watcher.take_changes();
        let scan_begin = Instant::now();
        core.pass_synthetic(|tracker| pass_gated(&load, tracker, changed.as_ref()));
        pass_ms.push(scan_begin.elapsed().as_millis());
        passes += 1;
    }
    println!(
        "bulk catch-up: cold start {cold_ms} ms; caught up in {passes} passes ({} ms median pass) within {:?}",
        median(&pass_ms),
        begin.elapsed()
    );
    assert!(load.bulk_caught_up(&core.tracker), "bulk scan must catch up");
    assert!(passes <= 20, "bulk catch-up must stay within bounded passes");
}

/// Quiet rounds: the look only stats, and unchanged files push no events.
/// Reported as counts (events pushed, ms per round) over the synthetic tree.
#[test]
#[ignore = "timing harness over synthetic load; run manually"]
fn perf_look_quiet_rounds() {
    let dir = TempDir::new().expect("temp root");
    let load = Load::build(dir.path(), FLOOD_FILES, BULK_FILES);
    let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
    let mut core = CollectorCore::hydrate(&mgr);
    core.pass_synthetic(|tracker| pass_gated(&load, tracker, None));
    let mut pushed_counts = Vec::new();
    let mut round_ms = Vec::new();
    for _ in 0..20 {
        let watcher = FileChangeWatcher::new();
        let begin = Instant::now();
        let pushed = core.look(&watcher);
        round_ms.push(begin.elapsed().as_millis());
        pushed_counts.push(pushed as u128);
    }
    println!(
        "quiet look rounds: {} events median per round (cursors {}), {} ms median stat round",
        median(&pushed_counts),
        core.tracker.cursors.len(),
        median(&round_ms)
    );
    assert_eq!(
        median(&pushed_counts),
        0,
        "an unchanged tree must not push look events"
    );
}
