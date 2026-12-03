pub mod account;
pub(crate) mod desktop_token;
pub mod registry_file;
pub mod routes;
pub mod transcript;
pub mod usage;

#[cfg(test)]
mod tests;

use crate::agents::common::{file_mtime_ms, is_recently_modified, read_jsonl_incremental_with_offsets};
use crate::agents::types::{AccountQuotaView, ScanContext, ScanOutput, TrackerState};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Discovers all Claude Code config directories:
/// - `CLAUDE_CONFIG_DIR` (supports single path or OS-separated multi-dir list)
/// - `<home>/.claude` and `<home>/.config/claude` for every host/WSL home in `ctx.homes`.
pub fn discover_config_dirs(ctx: &ScanContext) -> Vec<(PathBuf, Option<PathBuf>)> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    if let Some(env_val) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        for path in std::env::split_paths(&env_val) {
            if !path.as_os_str().is_empty() && seen.insert(path.clone()) {
                dirs.push((path, ctx.primary_home.clone()));
            }
        }
    }

    for home in &ctx.homes {
        for rel in [".claude", ".config/claude"] {
            let candidate = home.join(rel);
            if candidate.is_dir() && seen.insert(candidate.clone()) {
                dirs.push((candidate, Some(home.clone())));
            }
        }
    }
    dirs
}

/// Scans a single Claude Code config directory (`projects/` transcripts, `subagents/`,
/// `sessions/<pid>.json` registry, and `settings*.json` routing).
pub fn scan_config_dir(
    config_dir: &Path,
    tracker: &mut TrackerState,
    within_secs: u64,
) -> ScanOutput {
    let mut out = ScanOutput::default();
    let projects_root = config_dir.join("projects");
    if !projects_root.is_dir() {
        return out;
    }

    let route = routes::detect_route(config_dir);
    let registry_map = registry_file::scan_registry(config_dir);

    let Ok(proj_dirs) = fs::read_dir(&projects_root) else {
        return out;
    };

    for proj in proj_dirs.flatten() {
        let proj_path = proj.path();
        if !proj_path.is_dir() {
            continue;
        }
        scan_project_dir(&proj_path, &route, &registry_map, tracker, within_secs, &mut out);
    }

    out
}

fn scan_project_dir(
    proj_path: &Path,
    route: &routes::RouteInfo,
    registry_map: &std::collections::HashMap<String, registry_file::RegistryEntry>,
    tracker: &mut TrackerState,
    within_secs: u64,
    out: &mut ScanOutput,
) {
    let Ok(entries) = fs::read_dir(proj_path) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if path.extension().and_then(|e| e.to_str()) == Some("jsonl")
                && is_recently_modified(&path, within_secs)
            {
                let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                let reg = registry_map.get(stem);
                let lines = read_jsonl_incremental_with_offsets(&path, tracker);
                let mtime_ms = file_mtime_ms(&path);
                let parsed = transcript::parse_transcript_lines(
                    &path, &lines, mtime_ms, false, None, route, reg, tracker,
                );
                out.extend(parsed);
            }
        } else if path.is_dir() {
            let dir_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if dir_name == "subagents" {
                scan_subagents_dir(&path, None, route, tracker, within_secs, out);
            } else {
                // Claude Code also stores per-session subagents at `<project>/<session_id>/subagents/*.jsonl`
                let nested = path.join("subagents");
                if nested.is_dir() {
                    scan_subagents_dir(&nested, Some(dir_name), route, tracker, within_secs, out);
                }
            }
        }
    }
}

fn scan_subagents_dir(
    dir: &Path,
    parent_hint: Option<&str>,
    route: &routes::RouteInfo,
    tracker: &mut TrackerState,
    within_secs: u64,
    out: &mut ScanOutput,
) {
    let Ok(files) = fs::read_dir(dir) else {
        return;
    };
    for entry in files.flatten() {
        let path = entry.path();
        if path.is_file()
            && path.extension().and_then(|e| e.to_str()) == Some("jsonl")
            && is_recently_modified(&path, within_secs)
        {
            let lines = read_jsonl_incremental_with_offsets(&path, tracker);
            let mtime_ms = file_mtime_ms(&path);
            let parsed = transcript::parse_transcript_lines(
                &path,
                &lines,
                mtime_ms,
                true,
                parent_hint,
                route,
                None,
                tracker,
            );
            out.extend(parsed);
        }
    }
}

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for (config_dir, _) in discover_config_dirs(ctx) {
        out.extend(scan_config_dir(&config_dir, tracker, 30 * 60));
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    account::poll_accounts(ctx)
}
