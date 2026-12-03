//! WorkBuddy, CodeBuddy, and CodeBuddy CN scanner and official account quota reader.
mod account;
mod copilot;
mod crypto;
pub(crate) mod items;
mod limits;
mod resources;
mod summary;
mod transcript;
mod usage;
mod vscdb;
pub mod web;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;
#[cfg(not(windows))]
mod unix_stub;
#[cfg(not(windows))]
use unix_stub as platform;

#[cfg(test)]
mod workbuddy_tests;

use crate::agents::common::is_recently_modified;
use crate::agents::types::{AccountQuotaView, ScanContext, ScanOutput, TrackerState};
use crate::protocol::AgentKind;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const RECENT_FILE_WINDOW_SECS: u64 = 30 * 24 * 3600;
const MAX_WALK_DEPTH: usize = 4;

/// Scans JSONL session transcripts (including `subagents/`) for WorkBuddy, CodeBuddy,
/// and CodeBuddy CN across all candidate homes and AppData locations.
pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    let mut seen_files: HashSet<PathBuf> = HashSet::new();

    for (agent, root) in project_roots(ctx) {
        let mut files = Vec::new();
        collect_jsonl_files(&root, 0, &mut files);
        files.sort();
        for path in files {
            if !seen_files.insert(path.clone()) {
                continue;
            }
            if !is_recently_modified(&path, RECENT_FILE_WINDOW_SECS) {
                continue;
            }
            transcript::parse_jsonl_file(agent, &path, tracker, &mut out);
        }
    }

    rollup_subagent_counts(tracker, &mut out);
    out
}

/// Polls official account quotas for WorkBuddy, CodeBuddy, and CodeBuddy CN.
pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    account::poll_accounts(ctx)
}

pub(crate) fn project_roots(ctx: &ScanContext) -> Vec<(AgentKind, PathBuf)> {
    let mut roots = Vec::new();
    let mut seen: HashSet<(AgentKind, PathBuf)> = HashSet::new();
    let mut push_if_dir = |agent: AgentKind, path: PathBuf| {
        if path.is_dir() && seen.insert((agent, path.clone())) {
            roots.push((agent, path));
        }
    };

    if let Some(cb_dir) = std::env::var_os("CODEBUDDY_CONFIG_DIR").map(PathBuf::from) {
        let lowered = cb_dir.to_string_lossy().to_ascii_lowercase();
        if !lowered.contains(".workbuddy") {
            push_if_dir(AgentKind::CodeBuddy, cb_dir.join("projects"));
        }
    }

    for home in &ctx.homes {
        push_if_dir(AgentKind::WorkBuddy, home.join(".workbuddy").join("projects"));
        push_if_dir(
            AgentKind::WorkBuddy,
            home.join(".workbuddy-ai").join("projects"),
        );
        push_if_dir(AgentKind::CodeBuddy, home.join(".codebuddy").join("projects"));
        push_if_dir(
            AgentKind::CodeBuddyCn,
            home.join(".codebuddy-cn").join("projects"),
        );
    }

    if let Some(ref appdata) = ctx.appdata {
        push_if_dir(AgentKind::WorkBuddy, appdata.join("WorkBuddy").join("projects"));
        push_if_dir(AgentKind::CodeBuddy, appdata.join("CodeBuddy").join("projects"));
        push_if_dir(
            AgentKind::CodeBuddyCn,
            appdata.join("CodeBuddy CN").join("projects"),
        );
    }

    if let Some(ref local) = ctx.local_appdata {
        push_if_dir(AgentKind::WorkBuddy, local.join("WorkBuddy").join("projects"));
        push_if_dir(AgentKind::CodeBuddy, local.join("CodeBuddy").join("projects"));
        push_if_dir(
            AgentKind::CodeBuddyCn,
            local.join("CodeBuddy CN").join("projects"),
        );
    }

    roots
}

fn collect_jsonl_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_WALK_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_jsonl_files(&path, depth + 1, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jsonl"))
        {
            out.push(path);
        }
    }
}

fn rollup_subagent_counts(tracker: &TrackerState, out: &mut ScanOutput) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for meta in tracker.session_meta.values() {
        if let Some(ref parent) = meta.parent_session_id {
            *counts.entry(parent.clone()).or_insert(0) += 1;
        }
    }
    for delta in &mut out.sessions {
        if let Some(&count) = counts.get(&delta.session_id) {
            delta.subagent_count = Some(count);
        }
    }
}
