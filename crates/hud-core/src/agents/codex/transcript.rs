//! Codex rollout transcript discovery, `.zst` archive reading, rollback
//! segment handling, tool tracking, and `thread_spawn` subagent metadata.
pub use super::filter::{
    extract_user_prompt, is_real_user_text, is_user_words, CONTEXT_OPENINGS,
};
use super::providers::codex_client_surface;
use crate::agents::common::{
    file_mtime_ms, is_recently_modified, read_jsonl_incremental_with_offsets, read_zstd_lines,
};
use crate::agents::types::{FileCursor, TrackerState};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Returns the canonical rollout segment name (e.g. `rollout-<time>-<id>.jsonl`
/// or `rollout-<time>-<id>_<segment>.jsonl`) after stripping `.zst`/`.zstd`,
/// or `""` for non-rollout files.
pub fn rollout_segment(path: &Path) -> &str {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let stripped = [".zst", ".zstd"]
        .into_iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(name);
    if stripped.starts_with("rollout-") && stripped.ends_with(".jsonl") {
        stripped
    } else {
        ""
    }
}

/// Returns `true` if `path` is a zstd-compressed rollout archive (`.zst`/`.zstd`).
pub fn is_zstd_rollout(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(".zst") || n.ends_with(".zstd"))
}

/// Parsed metadata extracted from a Codex `session_meta` rollout line.
#[derive(Debug, Clone, Default)]
pub struct ParsedSessionMeta {
    pub session_id: Option<String>,
    pub cwd: Option<String>,
    pub model_provider: Option<String>,
    pub client_surface: Option<String>,
    pub parent_session_id: Option<String>,
    pub agent_name: Option<String>,
    pub is_subagent: bool,
    pub is_internal: bool,
    pub inherited_through: Option<u64>,
}

/// Parses `session_meta` payload including `thread_spawn` parent/child links.
pub fn parse_session_meta(value: &Value) -> Option<ParsedSessionMeta> {
    if value["type"] != "session_meta" {
        return None;
    }
    let payload = &value["payload"];
    let session_id = payload["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let cwd = payload["cwd"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let model_provider = payload["model_provider"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let client_surface = codex_client_surface(
        payload["source"].as_str(),
        payload["originator"].as_str(),
    );
    let subagent = &payload["source"]["subagent"];
    let is_subagent = !subagent.is_null();
    let is_internal = subagent["other"] == "guardian";
    let spawn = &subagent["thread_spawn"];
    let parent_session_id = payload["parent_thread_id"]
        .as_str()
        .or_else(|| spawn["parent_thread_id"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let agent_path = spawn["agent_path"].as_str().and_then(|p| {
        let trimmed = p.trim().trim_end_matches('/');
        trimmed.rsplit('/').next().filter(|s| !s.is_empty())
    });
    let nickname = spawn["agent_nickname"]
        .as_str()
        .or_else(|| payload["agent_nickname"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let agent_name = agent_path.or(nickname).map(str::to_owned);
    let inherited_through = payload["subagent_history_start_ordinal"].as_u64();

    Some(ParsedSessionMeta {
        session_id,
        cwd,
        model_provider,
        client_surface,
        parent_session_id,
        agent_name,
        is_subagent,
        is_internal,
        inherited_through,
    })
}

/// Returns `true` if a rollout line is inherited copied history from a forked
/// parent thread (`ordinal <= inherited_through`), which should not be double-metered.
pub fn is_inherited_line(value: &Value, inherited_through: Option<u64>) -> bool {
    let Some(limit) = inherited_through else {
        return false;
    };
    value["ordinal"]
        .as_u64()
        .or_else(|| value["payload"]["ordinal"].as_u64())
        .is_some_and(|ord| ord <= limit)
}

/// Tool call lifecycle event extracted from a Codex `response_item`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolEvent {
    Start { call_id: Option<String>, name: String },
    End { call_id: Option<String> },
}

/// Extracts tool call start/end events from a `response_item` line.
pub fn extract_tool_event(value: &Value) -> Option<ToolEvent> {
    if value["type"] != "response_item" {
        return None;
    }
    let payload = &value["payload"];
    let call_id = payload["call_id"].as_str().map(str::to_owned);
    match payload["type"].as_str()? {
        "function_call" | "custom_tool_call" => {
            let name = payload["name"].as_str().unwrap_or("tool").to_owned();
            Some(ToolEvent::Start { call_id, name })
        }
        "local_shell_call" => Some(ToolEvent::Start {
            call_id,
            name: "shell".to_owned(),
        }),
        "web_search_call" => Some(ToolEvent::Start {
            call_id,
            name: "web_search".to_owned(),
        }),
        "function_call_output" | "custom_tool_call_output" | "local_shell_call_output" => {
            Some(ToolEvent::End { call_id })
        }
        _ => None,
    }
}

/// Returns `true` when the line records a Codex context compaction.
pub fn is_compacted_line(value: &Value) -> bool {
    value["type"] == "compacted"
}

/// Discovers rollout files across the newest `max_days` day folders in
/// `<codex_home>/sessions/YYYY/MM/DD/` and `<codex_home>/archived_sessions/`,
/// recognizing `.jsonl`, `_<segment>.jsonl`, and `.jsonl.zst` / `.jsonl.zstd`.
pub fn discover_rollout_files(
    codex_home: &Path,
    max_days: usize,
    max_age_secs: Option<u64>,
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let sessions_root = codex_home.join("sessions");
    if sessions_root.is_dir() {
        for day_dir in recent_day_dirs(&sessions_root, max_days) {
            collect_rollouts_in_dir(&day_dir, max_age_secs, &mut files);
        }
    }
    let archived = codex_home.join("archived_sessions");
    if archived.is_dir() {
        collect_rollouts_in_dir(&archived, max_age_secs, &mut files);
    }
    files.sort_by(|a, b| {
        rollout_segment(a)
            .cmp(rollout_segment(b))
            .then_with(|| a.cmp(b))
    });
    files
}

fn collect_rollouts_in_dir(dir: &Path, max_age_secs: Option<u64>, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if rollout_segment(&path).is_empty() || !path.is_file() {
            continue;
        }
        if let Some(secs) = max_age_secs {
            if !is_recently_modified(&path, secs) {
                continue;
            }
        }
        out.push(path);
    }
}

/// Returns up to `max_days` newest `YYYY/MM/DD` directories under `sessions_root`.
pub fn recent_day_dirs(sessions_root: &Path, max_days: usize) -> Vec<PathBuf> {
    let digit_dirs = |dir: &Path| -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            })
            .collect();
        dirs.sort();
        dirs.reverse();
        dirs
    };
    let mut days = Vec::new();
    'years: for year in digit_dirs(sessions_root) {
        for month in digit_dirs(&year) {
            for day in digit_dirs(&month) {
                days.push(day);
                if days.len() >= max_days {
                    break 'years;
                }
            }
        }
    }
    days
}

/// Reads new JSONL lines from either a plain `.jsonl` rollout (incremental byte
/// cursor) or a `.jsonl.zst` / `.jsonl.zstd` compressed archive (decoded once per
/// `(file_size, modified_ms)` change). Returns `(line_no, byte_offset, text)`.
pub fn read_rollout_lines(path: &Path, tracker: &mut TrackerState) -> Vec<(u64, u64, String)> {
    if !is_zstd_rollout(path) {
        return read_jsonl_incremental_with_offsets(path, tracker);
    }
    let Ok(meta) = fs::metadata(path) else {
        return Vec::new();
    };
    let file_size = meta.len();
    let modified_ms = file_mtime_ms(path);
    if let Some(cur) = tracker.cursors.get(path) {
        if cur.file_size == file_size && cur.modified_ms == modified_ms && cur.line_no > 0 {
            return Vec::new();
        }
    }
    let Ok(lines) = read_zstd_lines(path) else {
        return Vec::new();
    };
    let last_line = lines.last().map(|(l, _)| *l).unwrap_or(0);
    tracker.cursors.insert(
        path.to_path_buf(),
        FileCursor {
            byte_offset: file_size,
            line_no: last_line,
            file_size,
            modified_ms,
            file_id: Some(rollout_segment(path).to_string()),
        },
    );
    lines
        .into_iter()
        .map(|(line_no, text)| (line_no, line_no, text))
        .collect()
}
