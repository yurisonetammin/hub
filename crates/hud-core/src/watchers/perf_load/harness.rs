//! Drives looks and passes over the synthetic load and turns them into the
//! numbers the timing tests assert on: per-append discovery latency, the last
//! batch's catch-up, and what each look round stat-checked.
use super::fixture::{Load, APPENDS_PER_WAVE, BULK_FILES, FLOOD_FILES, WAVE_PERIOD};
use super::scan::pass_gated;
use crate::protocol::DEFAULT_PIPE_NAME;
use crate::state::HudStateManager;
use crate::watchers::checkpoints::{look_candidates, stale_active_files};
use crate::watchers::collector::CollectorCore;
use crate::watchers::fs_watch::FileChangeWatcher;
use crate::watchers::{LOOK, LOOK_MAX_FILES, SPACING};
use std::fs;
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// Extra look rounds after the last append, so the final batch is measured
/// instead of assumed.
pub(super) const DRAIN_ROUNDS: u32 = 6;

/// One silent append waiting to be noticed.
struct Pending {
    at: Instant,
    /// File length right after this append: the cursor has to reach it.
    end: u64,
    /// Look rounds that have run since the append.
    looks: u32,
}

/// Numbers for one mode of the steady run.
pub(super) struct RunNumbers {
    pub cold_ms: u128,
    pub cold_files: usize,
    pub appends: usize,
    pub noticed: usize,
    /// Per-append discovery latency: from the append to the pass that read it.
    pub notice_ms: Vec<u128>,
    /// Per-append look rounds until it was discovered.
    pub notice_looks: Vec<u32>,
    /// The last batch: from the final append to the tracker catching up.
    pub tail_ms: u128,
    pub tail_rounds: u32,
    pub pass_ms: Vec<u128>,
    pub look_ms: Vec<u128>,
    /// Files that entered the look's ranking each round.
    pub look_candidates: Vec<usize>,
    pub look_pushed: Vec<usize>,
}

impl RunNumbers {
    pub(super) fn missed(&self) -> usize {
        self.appends.saturating_sub(self.noticed)
    }

    pub(super) fn max_notice_looks(&self) -> u32 {
        self.notice_looks.iter().copied().max().unwrap_or(0)
    }
}

/// One steady run's mutable state: the collector core, the change watcher and
/// everything the metrics are derived from.
struct Round<'a> {
    load: &'a Load,
    core: CollectorCore,
    watcher: FileChangeWatcher,
    /// `true` reproduces the pre-fix look: no activity/churn bookkeeping and
    /// the head of the ranking only.
    legacy: bool,
    numbers: RunNumbers,
    pending: Vec<Pending>,
    last_look: Instant,
    last_pass: Instant,
    last_append_at: Instant,
}

impl Round<'_> {
    fn look(&mut self) {
        self.last_look = Instant::now();
        for item in self.pending.iter_mut() {
            item.looks += 1;
        }
        let begin = Instant::now();
        let pushed = if self.legacy {
            self.core.activity.clear();
            self.core.churn.clear();
            let paths = stale_active_files(
                &self.core.tracker,
                &self.core.activity,
                &self.core.churn,
                LOOK_MAX_FILES,
            );
            let pushed = paths.len();
            for path in paths {
                self.watcher.push_change(path);
            }
            pushed
        } else {
            self.core.look(&self.watcher)
        };
        self.numbers.look_ms.push(begin.elapsed().as_millis());
        self.numbers.look_pushed.push(pushed);
        self.numbers.look_candidates.push(look_candidates(
            &self.core.tracker,
            &self.core.activity,
            &self.core.churn,
        ));
    }

    fn pass(&mut self) {
        let changed = self.watcher.take_changes();
        let begin = Instant::now();
        let load = self.load;
        self.core
            .pass_synthetic(|tracker| pass_gated(load, tracker, changed.as_ref()));
        self.numbers.pass_ms.push(begin.elapsed().as_millis());
        self.last_pass = Instant::now();
        self.settle();
    }

    /// Every pending append whose bytes the active cursor has now consumed is
    /// a discovery; what is left is still waiting for a look slot.
    fn settle(&mut self) {
        let end = self
            .core
            .tracker
            .cursors
            .get(&self.load.active)
            .map(|cursor| cursor.byte_offset)
            .unwrap_or(0);
        let now = Instant::now();
        let mut still = Vec::with_capacity(self.pending.len());
        for item in std::mem::take(&mut self.pending) {
            if item.end <= end {
                self.numbers.noticed += 1;
                self.numbers.notice_ms.push(now.duration_since(item.at).as_millis());
                self.numbers.notice_looks.push(item.looks);
            } else {
                still.push(item);
            }
        }
        self.pending = still;
        if self.pending.is_empty() {
            self.numbers.tail_ms = now.duration_since(self.last_append_at).as_millis();
        }
    }

    fn append(&mut self, serial: u64) {
        self.load.append_active(serial);
        let end = fs::metadata(&self.load.active).map(|meta| meta.len()).unwrap_or(0);
        let at = Instant::now();
        self.last_append_at = at;
        self.pending.push(Pending { at, end, looks: 0 });
    }

    /// One collector tick: looks on their 3s cadence, passes on the 2s spacing.
    fn tick(&mut self) {
        if self.last_look.elapsed() >= LOOK {
            self.look();
        }
        if self.watcher.has_pending_activity() && self.last_pass.elapsed() >= SPACING {
            self.pass();
        }
    }
}

pub(super) fn run_mode(mode: &str, waves: usize) -> RunNumbers {
    let dir = TempDir::new().expect("temp root");
    let load = Load::build(dir.path(), FLOOD_FILES, BULK_FILES);
    let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
    let mut core = CollectorCore::hydrate(&mgr);
    let watcher = FileChangeWatcher::new();

    // Cold start: full pass over every synthetic file.
    let cold_begin = Instant::now();
    core.pass_synthetic(|tracker| pass_gated(&load, tracker, None));
    let cold_ms = cold_begin.elapsed().as_millis();
    let cold_files = core.tracker.cursors.len();

    let now = Instant::now();
    let mut round = Round {
        load: &load,
        core,
        watcher,
        legacy: mode == "before",
        numbers: RunNumbers {
            cold_ms,
            cold_files,
            appends: 0,
            noticed: 0,
            notice_ms: Vec::new(),
            notice_looks: Vec::new(),
            tail_ms: 0,
            tail_rounds: 0,
            pass_ms: Vec::new(),
            look_ms: Vec::new(),
            look_candidates: Vec::new(),
            look_pushed: Vec::new(),
        },
        pending: Vec::new(),
        last_look: now,
        last_pass: now,
        last_append_at: now,
    };

    let run_begin = Instant::now();
    let mut next_wave = run_begin;
    let mut appends_this_wave = APPENDS_PER_WAVE;
    let mut serial = 1u64;
    while run_begin.elapsed() < WAVE_PERIOD * waves as u32 {
        // The flood: one bulk rewrite burst per wave, fs events fired.
        if Instant::now() >= next_wave {
            load.rewrite_flood(&round.watcher);
            next_wave += WAVE_PERIOD;
            appends_this_wave = 0;
        }
        // The session at work: silent appends, no fs events at all.
        if appends_this_wave < APPENDS_PER_WAVE {
            round.append(serial);
            serial += 1;
            appends_this_wave += 1;
        }
        std::thread::sleep(Duration::from_millis(200));
        round.tick();
    }
    round.numbers.appends = (serial - 1) as usize;

    let mut rounds = 0;
    while !round.pending.is_empty() && rounds < DRAIN_ROUNDS {
        std::thread::sleep(Duration::from_millis(200));
        if round.last_look.elapsed() >= LOOK {
            round.look();
            rounds += 1;
        }
        if round.watcher.has_pending_activity() && round.last_pass.elapsed() >= SPACING {
            round.pass();
        }
    }
    round.numbers.tail_rounds = rounds;
    round.numbers
}

pub(super) fn median(values: &[u128]) -> u128 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted.get(sorted.len() / 2).copied().unwrap_or(0)
}

fn median_usize(values: &[usize]) -> u128 {
    median(&values.iter().map(|value| *value as u128).collect::<Vec<_>>())
}

pub(super) fn report(mode: &str, run: usize, numbers: &RunNumbers) {
    println!(
        "{mode} run {run}: cold start {} ms over {} files; silent appends noticed {}/{}, missed {} (per-append discovery median {} ms, max {} ms, max {} look rounds); last batch caught up in {} ms ({} drain rounds); pass median {} ms; look median {} ms; look stat-checked median {} of {} (events median {})",
        numbers.cold_ms,
        numbers.cold_files,
        numbers.noticed,
        numbers.appends,
        numbers.missed(),
        median(&numbers.notice_ms),
        numbers.notice_ms.iter().copied().max().unwrap_or(0),
        numbers.max_notice_looks(),
        numbers.tail_ms,
        numbers.tail_rounds,
        median(&numbers.pass_ms),
        median(&numbers.look_ms),
        median_usize(&numbers.look_candidates),
        LOOK_MAX_FILES,
        median_usize(&numbers.look_pushed),
    );
}
