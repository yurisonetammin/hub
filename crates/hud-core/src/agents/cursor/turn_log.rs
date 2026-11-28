use crate::agents::common::{
    is_local_provider_url, make_event_key, project_from_cwd, read_jsonl_incremental,
};
use crate::agents::types::{ScanOutput, SessionDelta, TrackerState, UsageDelta, UsageMark};
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Scans Cursor agent turn logs (`turns-YYYY-MM.jsonl`) in `dir`, emitting
/// real 5-token `UsageDelta` records and `SessionDelta` updates.
pub fn scan_turn_logs_dir(dir: &Path, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !is_turn_log_name(name) || !path.is_file() {
            continue;
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("cursor");
        let lines = read_jsonl_incremental(&path, tracker);
        for (line_no, raw) in lines {
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            parse_turn_log_line(&v, stem, line_no, tracker, &mut out);
        }
    }
    out
}

fn is_turn_log_name(name: &str) -> bool {
    let Some(month) = name
        .strip_prefix("turns-")
        .and_then(|s| s.strip_suffix(".jsonl"))
    else {
        return false;
    };
    let bytes = month.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || b.is_ascii_digit())
}

/// Parses one JSONL record written by Cursor's `stop` hook turn log.
pub fn parse_turn_log_line(
    v: &Value,
    file_stem: &str,
    line_no: u64,
    tracker: &mut TrackerState,
    out: &mut ScanOutput,
) {
    let Some(session_id) = v["session"]
        .as_str()
        .or_else(|| v["conversation_id"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 512)
    else {
        return;
    };
    let normalized_sid = if session_id.starts_with("cursor:") {
        session_id.to_string()
    } else {
        format!("cursor:{session_id}")
    };
    let at_ms = v["at"].as_i64().filter(|t| *t > 0).unwrap_or(0);
    if at_ms == 0 {
        return;
    }
    let cwd = v["workspace"]
        .as_str()
        .or_else(|| v["workspace_roots"][0].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let model = v["model"]
        .as_str()
        .or_else(|| v["model_id"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown")
        .to_string();

    let usage_obj = v.get("usage").unwrap_or(v);
    let (input_tokens, output_tokens, reasoning_tokens, cache_read, cache_write) =
        extract_turn_tokens(usage_obj);

    let turn_id = v["turn"]
        .as_str()
        .or_else(|| v["generation_id"].as_str())
        .filter(|s| !s.is_empty())
        .map(|t| format!("turn:{t}"));

    // One prompt mark per new turn id so the UI can draw per-turn token bars.
    if let Some(turn) = &turn_id {
        let mark_key = format!("cursor:mark:{normalized_sid}:{turn}");
        if tracker.seen_ids.insert(mark_key) {
            out.marks.push(UsageMark::prompt(AgentKind::Cursor, normalized_sid.clone(), at_ms));
        }
    }

    if input_tokens + output_tokens + reasoning_tokens + cache_read + cache_write > 0 {
        let event_key = make_event_key(
            AgentKind::Cursor,
            &normalized_sid,
            turn_id.as_deref(),
            file_stem,
            line_no,
        );
        let provider = infer_cursor_model_provider(&model);
        out.usages.push(UsageDelta { tools: Vec::new(),
            event_key,
            timestamp_ms: at_ms,
            agent: AgentKind::Cursor,
            session_id: normalized_sid.clone(),
            project: project_from_cwd(AgentKind::Cursor, cwd.as_deref()),
            model: model.clone(),
            input_tokens,
            output_tokens,
            reasoning_tokens,
            cache_read_tokens: cache_read,
            cache_write_tokens: cache_write,
            model_provider: Some(provider.clone()),
            is_local_free: is_local_provider_url(&provider),
            duration_ms: v["duration_ms"].as_u64(),
            context_window: None,
            compacted: false,
        });
    }

    let mut delta = SessionDelta::new(
        AgentKind::Cursor,
        normalized_sid,
        SessionStatus::Done,
        "Cursor 回合已完成",
        at_ms,
    );
    delta.cwd = cwd;
    delta.model = (model != "Unknown").then_some(model);
    delta.client_surface = Some("IDE".to_string());
    delta.last_duration_ms = v["duration_ms"].as_u64();
    out.sessions.push(delta);
}

fn extract_turn_tokens(u: &Value) -> (u64, u64, u64, u64, u64) {
    if u.get("input").is_some() || u.get("output").is_some() {
        (
            u["input"].as_u64().unwrap_or(0),
            u["output"].as_u64().unwrap_or(0),
            u["reasoning"].as_u64().unwrap_or(0),
            u["read"].as_u64().unwrap_or(0),
            u["write"].as_u64().unwrap_or(0),
        )
    } else {
        let raw_in = u["input_tokens"].as_u64().unwrap_or(0);
        let out = u["output_tokens"].as_u64().unwrap_or(0);
        let read = u["cache_read_tokens"].as_u64().unwrap_or(0);
        let write = u["cache_write_tokens"].as_u64().unwrap_or(0);
        let reasoning = u["reasoning_tokens"].as_u64().unwrap_or(0);
        let fresh_in = if raw_in >= read { raw_in - read } else { raw_in };
        (fresh_in, out, reasoning, read, write)
    }
}

fn infer_cursor_model_provider(model: &str) -> String {
    let lower = model.to_ascii_lowercase();
    if lower.contains("claude") {
        "anthropic".to_string()
    } else if lower.contains("gpt")
        || lower.starts_with("o1")
        || lower.starts_with("o3")
        || lower.starts_with("o4")
    {
        "openai".to_string()
    } else if lower.contains("gemini") {
        "google".to_string()
    } else if lower.contains("grok") {
        "xai".to_string()
    } else if lower.contains("deepseek") {
        "deepseek".to_string()
    } else {
        "cursor".to_string()
    }
}
