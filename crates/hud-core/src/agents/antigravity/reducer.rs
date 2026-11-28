//! Antigravity JSONL transcript reducer: maps real `USER_INPUT`, `PLANNER_RESPONSE`,
//! `TOOL_RESPONSE`, and `GENERIC` lines to `SessionDelta` and 5-token `UsageDelta`.
use super::transcript::{
    clean_user_content, client_from_path, derive_prompt_title, last_paragraph, non_empty_text,
    session_id_from_path, tool_name,
};
use crate::agents::common::{
    file_mtime_ms, make_event_key, parse_rfc3339_ms, project_from_cwd, read_jsonl_incremental,
};
use crate::agents::registry;
use crate::agents::types::{ScanOutput, SessionDelta, SessionMeta, TrackerState, UsageDelta};
use crate::protocol::{AgentKind, SessionSource, SessionStatus};
use serde_json::Value;
use std::path::Path;

const MAX_CALL_DURATION_MS: u64 = 3_600_000;

/// Incrementally reads new lines from an Antigravity `transcript.jsonl` file and
/// reduces them into session state updates and deterministic usage records.
pub fn scan_transcript_file(path: &Path, tracker: &mut TrackerState, now_ms: i64) -> ScanOutput {
    if path.file_name().is_none_or(|n| n != "transcript.jsonl") {
        return ScanOutput::default();
    }
    let Some(session_id) = session_id_from_path(path) else {
        return ScanOutput::default();
    };
    let lines = read_jsonl_incremental(path, tracker);
    if lines.is_empty() {
        return ScanOutput::default();
    }
    reduce_lines(
        &session_id,
        client_from_path(path),
        &lines,
        file_mtime_ms(path),
        now_ms,
        tracker,
    )
}

/// Pure line reducer for incremental or unit-tested Antigravity transcript feeds.
pub fn reduce_lines(
    session_id: &str,
    client_surface: Option<String>,
    lines: &[(u64, String)],
    fallback_ms: i64,
    _now_ms: i64,
    tracker: &mut TrackerState,
) -> ScanOutput {
    let mut out = ScanOutput::default();
    let req_key = format!("agy:req_at:{session_id}");
    let mut last_req = tracker
        .custom_kv
        .get(&req_key)
        .and_then(|s| s.parse::<i64>().ok());

    let meta_key = format!("antigravity:{session_id}");
    let mut meta = tracker.session_meta.get(&meta_key).cloned().unwrap_or_default();
    if meta.client_surface.is_none() {
        meta.client_surface = client_surface;
    }

    let mut latest_status: Option<SessionStatus> = None;
    let mut latest_activity: Option<String> = None;
    let mut latest_ts = fallback_ms;
    let mut touched = false;

    for (line_no, raw_line) in lines {
        let Ok(v) = serde_json::from_str::<Value>(raw_line) else {
            continue;
        };
        let at_ms = extract_timestamp_ms(&v).unwrap_or(fallback_ms);
        latest_ts = latest_ts.max(at_ms);
        if let Some(c) = extract_cwd(&v) {
            meta.cwd = Some(c);
        }
        if let Some(m) = extract_model(&v) {
            meta.model = Some(m);
        }

        match non_empty_text(&v["type"]).unwrap_or("") {
            "USER_INPUT" if v["source"] != "SYSTEM" => {
                touched = true;
                meta.active_tools.clear();
                meta.rate_limited = false;
                last_req = Some(at_ms);
                latest_status = Some(SessionStatus::Running);
                latest_activity = apply_user_input(&v, &mut meta);
            }
            "TOOL_RESPONSE" | "GENERIC" => {
                touched = true;
                last_req = Some(at_ms);
                close_active_tool(&mut meta.active_tools, &v);
                latest_status = Some(SessionStatus::Running);
                let name = non_empty_text(&v["name"]);
                latest_activity = Some(match (v["status"] == "ERROR", name) {
                    (true, Some(n)) => format!("工具返回错误: {n}"),
                    (true, None) => "工具调用返回错误".to_string(),
                    (false, Some(n)) => format!("工具已完成: {n}"),
                    (false, None) => "工具调用完成，继续规划".to_string(),
                });
            }
            "PLANNER_RESPONSE" => {
                touched = true;
                let (st, act) = apply_planner_response(&v, &mut meta);
                latest_status = Some(st);
                latest_activity = Some(act);

                let duration_ms = last_req.and_then(|start| {
                    let diff = at_ms.saturating_sub(start);
                    (diff > 0 && (diff as u64) <= MAX_CALL_DURATION_MS).then_some(diff as u64)
                });
                last_req = Some(at_ms);
                if duration_ms.is_some() {
                    meta.last_duration_ms = duration_ms;
                }
                if let Some(u) = build_usage_delta(session_id, *line_no, at_ms, &v, &meta, duration_ms) {
                    out.usages.push(u);
                }
            }
            _ => {}
        }
    }

    if let Some(ts) = last_req {
        tracker.custom_kv.insert(req_key, ts.to_string());
    }
    tracker.session_meta.insert(meta_key, meta.clone());

    if touched {
        let mut delta = SessionDelta::new(
            AgentKind::Antigravity,
            session_id,
            latest_status.unwrap_or(SessionStatus::Running),
            latest_activity.unwrap_or_else(|| "Antigravity 会话活动中".to_string()),
            latest_ts,
        );
        delta.cwd = meta.cwd;
        delta.title_hint = meta.title;
        delta.source = SessionSource::LogWatcher;
        delta.client_surface = meta.client_surface;
        delta.model = meta.model;
        delta.context_window = meta.context_window;
        delta.compacted = meta.compacted;
        delta.rate_limited = meta.rate_limited;
        delta.active_tools = meta.active_tools;
        delta.last_duration_ms = meta.last_duration_ms;
        out.sessions.push(delta);
    }
    out
}

fn apply_user_input(v: &Value, meta: &mut SessionMeta) -> Option<String> {
    if let Some(raw) = non_empty_text(&v["content"]) {
        let prompt = clean_user_content(raw);
        if !prompt.is_empty() {
            let preview = derive_prompt_title(&prompt);
            if meta.title.is_none() {
                meta.title = preview.clone();
            }
            if let Some(p) = preview {
                return Some(format!("处理请求: {p}"));
            }
        }
    }
    Some("Antigravity 正在处理请求".to_string())
}

fn apply_planner_response(v: &Value, meta: &mut SessionMeta) -> (SessionStatus, String) {
    let tools = extract_tool_names(v);
    let status_str = non_empty_text(&v["status"]).unwrap_or("");
    let err = non_empty_text(&v["error"]).or_else(|| non_empty_text(&v["error_message"]));
    meta.rate_limited = is_rate_limited(status_str, err);

    if !tools.is_empty() && !matches!(status_str, "ERROR" | "CANCELED" | "CANCELLED") {
        let act = format!("调用工具: {}", tools.join(", "));
        meta.active_tools = tools;
        return (SessionStatus::Running, act);
    }

    meta.active_tools.clear();
    match status_str {
        "DONE" => (
            SessionStatus::Done,
            non_empty_text(&v["content"])
                .and_then(last_paragraph)
                .unwrap_or_else(|| "Antigravity 回合已完成".to_string()),
        ),
        "CANCELED" | "CANCELLED" => (SessionStatus::Idle, "Antigravity 回合已取消".to_string()),
        "ERROR" | "FAILED" => (
            SessionStatus::Error,
            err.map(|e| format!("错误: {}", e.chars().take(100).collect::<String>()))
                .unwrap_or_else(|| "Antigravity 执行出错".to_string()),
        ),
        _ => (
            SessionStatus::Running,
            non_empty_text(&v["content"])
                .and_then(last_paragraph)
                .or_else(|| {
                    non_empty_text(&v["thinking"])
                        .and_then(last_paragraph)
                        .map(|t| format!("思考: {t}"))
                })
                .unwrap_or_else(|| "Antigravity 正在生成响应".to_string()),
        ),
    }
}

fn build_usage_delta(
    session_id: &str,
    line_no: u64,
    at_ms: i64,
    v: &Value,
    meta: &SessionMeta,
    duration_ms: Option<u64>,
) -> Option<UsageDelta> {
    let input = u64_val(&v["input_tokens"]);
    let cache_read = u64_val(&v["cache_read_tokens"]);
    let cache_write = u64_val(&v["cache_write_tokens"]);
    let raw_out = u64_val(&v["output_tokens"]);
    let raw_thinking = u64_val(&v["thinking_tokens"]);
    if input + cache_read + cache_write + raw_out + raw_thinking == 0 {
        return None;
    }

    // Subtract thinking from output so additive accounting never double-counts.
    let (output_tokens, reasoning_tokens) = if raw_out >= raw_thinking {
        (raw_out - raw_thinking, raw_thinking)
    } else if raw_out == 0 {
        (0, raw_thinking)
    } else {
        (0, raw_out)
    };

    let stable_step = v["step_index"].as_u64().map(|s| format!("step:{s}"));
    let event_key = make_event_key(
        AgentKind::Antigravity,
        session_id,
        stable_step.as_deref(),
        session_id,
        line_no,
    );
    let model = meta.model.clone().unwrap_or_else(|| {
        registry::descriptor(AgentKind::Antigravity)
            .default_model
            .to_string()
    });
    Some(UsageDelta { tools: Vec::new(),
        event_key,
        timestamp_ms: at_ms,
        agent: AgentKind::Antigravity,
        session_id: session_id.to_string(),
        project: project_from_cwd(AgentKind::Antigravity, meta.cwd.as_deref()),
        model,
        input_tokens: input,
        output_tokens,
        reasoning_tokens,
        cache_read_tokens: cache_read,
        cache_write_tokens: cache_write,
        model_provider: Some("google".to_string()),
        is_local_free: false,
        duration_ms,
        context_window: meta.context_window,
        compacted: meta.compacted,
    })
}

fn close_active_tool(active: &mut Vec<String>, v: &Value) {
    if active.is_empty() {
        return;
    }
    if let Some(name) = non_empty_text(&v["name"]).or_else(|| non_empty_text(&v["tool_name"])) {
        if let Some(pos) = active.iter().position(|t| t == name) {
            active.remove(pos);
            return;
        }
    }
    active.remove(0);
}

fn extract_tool_names(v: &Value) -> Vec<String> {
    v["tool_calls"]
        .as_array()
        .map(|arr| arr.iter().filter_map(tool_name).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn extract_timestamp_ms(v: &Value) -> Option<i64> {
    for key in ["created_at", "timestamp"] {
        if let Some(s) = v.get(key).and_then(Value::as_str) {
            if let Some(ms) = parse_rfc3339_ms(s) {
                return Some(ms);
            }
        } else if let Some(n) = v.get(key).and_then(Value::as_i64) {
            return Some(if n > 10_000_000_000 { n } else { n * 1000 });
        }
    }
    None
}

fn extract_cwd(v: &Value) -> Option<String> {
    non_empty_text(&v["cwd"])
        .or_else(|| non_empty_text(&v["workspace_path"]))
        .or_else(|| {
            v["workspacePaths"]
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(non_empty_text)
        })
        .map(str::to_owned)
}

fn extract_model(v: &Value) -> Option<String> {
    non_empty_text(&v["model"])
        .or_else(|| non_empty_text(&v["model_name"]))
        .or_else(|| non_empty_text(&v["modelName"]))
        .map(str::to_owned)
}

fn is_rate_limited(status: &str, error: Option<&str>) -> bool {
    status.eq_ignore_ascii_case("RATE_LIMITED")
        || error.is_some_and(|msg| {
            let l = msg.to_ascii_lowercase();
            l.contains("429") || l.contains("rate limit") || l.contains("resource_exhausted")
        })
}

fn u64_val(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| v.as_f64().filter(|f| f.is_finite() && *f >= 0.0).map(|f| f as u64))
        .unwrap_or(0)
}
