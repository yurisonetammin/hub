//! The generated tree the mixed-load harness runs on, plus the writes into it:
//! one active Codex rollout, quiet bulk rollouts and Antigravity transcripts,
//! all with generated content inside a temporary directory.
use crate::agents::{common::file_mtime_ms, types::TrackerState};
use crate::watchers::fs_watch::FileChangeWatcher;
use chrono::Utc;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(crate) const FLOOD_FILES: usize = 453;
pub(crate) const BULK_FILES: usize = 120;
/// Appends to the working session per wave; none of them fire an fs event, so
/// only the stat-only look can notice them.
pub(crate) const APPENDS_PER_WAVE: usize = 5;
pub(crate) const WAVES: usize = 6;
/// How often a bulk rewrite wave fires.
pub(crate) const WAVE_PERIOD: Duration = Duration::from_secs(4);

pub(crate) struct Load {
    pub codex_home: PathBuf,
    pub gemini_root: PathBuf,
    pub active: PathBuf,
    pub bulk: Vec<PathBuf>,
    pub flood: Vec<PathBuf>,
}

impl Load {
    /// A generated tree: one active Codex rollout, `bulk` quiet rollouts, and
    /// `flood` Antigravity transcripts under `<home>/.gemini`.
    pub(crate) fn build(home: &Path, flood: usize, bulk: usize) -> Load {
        let codex_home = home.join(".codex");
        let day = codex_home.join("sessions").join("2026").join("12").join("07");
        fs::create_dir_all(&day).expect("codex day dir");
        let gemini_root = home.join(".gemini");
        let stamp = Utc::now().to_rfc3339();
        let active = day.join("rollout-aaaa-active.jsonl");
        write_line(&active, &codex_line(&stamp, 0));
        let mut bulk_files = Vec::new();
        for index in 0..bulk {
            let path = day.join(format!("rollout-bbb-{index:04}.jsonl"));
            write_line(&path, &codex_line(&stamp, 0));
            bulk_files.push(path);
        }
        let mut flood_files = Vec::new();
        for index in 0..flood {
            let path = gemini_root
                .join("antigravity")
                .join("brain")
                .join(format!("conv-{index:04}"))
                .join(".system_generated")
                .join("logs")
                .join("transcript.jsonl");
            fs::create_dir_all(path.parent().expect("transcript dir")).expect("brain dir");
            write_line(&path, &transcript_line(index));
            flood_files.push(path);
        }
        Load {
            codex_home,
            gemini_root,
            active,
            bulk: bulk_files,
            flood: flood_files,
        }
    }

    /// One bulk rewrite wave over the flood, as a client rewriting hundreds of
    /// data containers would (same content, fresh mtime, fs events fired).
    /// Windows can serve a file's old metadata for a few milliseconds after a
    /// write, so each rewrite waits until its new stamp is visible; otherwise
    /// the churn bookkeeping would depend on metadata-cache timing.
    pub(crate) fn rewrite_flood(&self, watcher: &FileChangeWatcher) {
        for path in &self.flood {
            let index = flood_index(path);
            let before = file_mtime_ms(path);
            fs::write(path, format!("{}\n", transcript_line(index))).expect("rewrite flood");
            let deadline = Instant::now() + Duration::from_secs(2);
            while file_mtime_ms(path) == before && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            watcher.push_change(path.clone());
        }
    }

    /// A silent append to the working session: no fs event is fired.
    pub(crate) fn append_active(&self, serial: u64) {
        let line = codex_line(&Utc::now().to_rfc3339(), serial);
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(&self.active)
            .expect("open active");
        writeln!(file, "{line}").expect("append active");
    }

    pub(crate) fn append_bulk(&self, watcher: &FileChangeWatcher) {
        let stamp = Utc::now().to_rfc3339();
        for (index, path) in self.bulk.iter().enumerate() {
            let mut file = fs::OpenOptions::new().append(true).open(path).expect("open bulk");
            writeln!(file, "{}", codex_line(&stamp, index as u64)).expect("append bulk");
            watcher.push_change(path.clone());
        }
    }

    /// True once every bulk cursor has consumed its file to the end.
    pub(crate) fn bulk_caught_up(&self, tracker: &TrackerState) -> bool {
        self.bulk.iter().all(|path| caught_up(tracker, path))
    }

    pub(crate) fn active_caught_up(&self, tracker: &TrackerState) -> bool {
        caught_up(tracker, &self.active)
    }
}

fn caught_up(tracker: &TrackerState, path: &Path) -> bool {
    let end = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    tracker
        .cursors
        .get(path)
        .is_some_and(|cursor| cursor.byte_offset == end)
}

fn write_line(path: &Path, line: &str) {
    fs::write(path, format!("{line}\n")).expect("write line");
}

fn flood_index(path: &Path) -> usize {
    // The conv-XXXX directory somewhere above the transcript.
    let mut dir = path.parent();
    while let Some(current) = dir {
        if let Some(name) = current.file_name().and_then(|name| name.to_str()) {
            if let Some(digits) = name.strip_prefix("conv-") {
                return digits.parse().unwrap_or(0);
            }
        }
        dir = current.parent();
    }
    0
}

fn transcript_line(index: usize) -> String {
    format!(r#"{{"type":"GENERIC","text":"container {index} churn"}}"#)
}

fn codex_line(stamp: &str, serial: u64) -> String {
    format!(r#"{{"timestamp":"{stamp}","type":"event_msg","payload":{{"type":"user_message","message":"step {serial}"}}}}"#)
}
