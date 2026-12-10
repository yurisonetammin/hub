//! The scanners the two synthetic families run, with family gating mirroring
//! `scan_once`: flood-only events leave the Codex family alone.
use super::fixture::Load;
use crate::agents::{
    self,
    antigravity::reducer,
    types::{ScanOutput, TrackerState},
};
use chrono::Utc;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

pub(crate) fn pass_gated(
    load: &Load,
    tracker: &mut TrackerState,
    changed: Option<&HashSet<PathBuf>>,
) -> bool {
    let families = [("codex", vec![load.codex_home.clone()]),
        ("gemini", vec![load.gemini_root.clone()])];
    let due = |family: &str| -> bool {
        changed.is_none_or(|set| {
            families
                .iter()
                .find(|(name, _)| *name == family)
                .is_some_and(|(_, roots)| {
                    roots.iter().any(|root| {
                        set.iter()
                            .any(|path| path.starts_with(root) || root.starts_with(path))
                    })
                })
        })
    };
    let now_ms = Utc::now().timestamp_millis();
    let mut out = ScanOutput::default();
    if due("codex") {
        agents::codex::scan_codex_home(&load.codex_home, now_ms, tracker, &mut out);
    }
    if due("gemini") {
        for path in walk_transcripts(load) {
            out.extend(reducer::scan_transcript_file(&path, tracker, now_ms));
        }
    }
    !out.sessions.is_empty() || !out.usages.is_empty() || !out.marks.is_empty()
}

fn walk_transcripts(load: &Load) -> Vec<PathBuf> {
    let brain = load.gemini_root.join("antigravity").join("brain");
    let Ok(entries) = fs::read_dir(&brain) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let transcript = entry
            .path()
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl");
        if transcript.is_file() {
            found.push(transcript);
        }
    }
    found
}
