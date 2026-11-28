use crate::agents::claude::registry_file::{entrypoint_to_surface, RegistryEntry};
use crate::agents::claude::routes::RouteInfo;
use crate::agents::claude::usage::extract_usage_delta;
use crate::agents::common::parse_rfc3339_ms;
use crate::agents::types::{ScanOutput, SessionDelta, TrackerState, UsageMark};
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

/// Returns true for Claude Code 2.1.299+ `api-request*` copy lines, which duplicate
/// conversation content and must not be metered or treated as prompts.
pub fn is_request_copy(value: &Value) -> bool {
    value["type"]
        .as_str()
        .is_some_and(|kind| kind.starts_with("api-request"))
}

/// Returns true when a user line represents an actual user prompt (not tool_result,
/// compact summary, meta system reminder, local slash command, or managed project wake).
pub fn is_claude_prompt(value: &Value) -> bool {
    if is_request_copy(value) {
        return false;
    }
    let message = &value["message"];
    let role = message["role"].as_str().or_else(|| value["type"].as_str());
    let content = &message["content"];
    let parts = content.as_array().map(Vec::as_slice).unwrap_or_default();
    let text = content.as_str().or_else(|| {
        parts
            .iter()
            .find(|p| p["type"] == "text")
            .and_then(|p| p["text"].as_str())
    });
    if role != Some("user")
        || value["isCompactSummary"] == true
        || (value["isMeta"] == true && value["origin"]["kind"] != "peer")
        || parts.iter().any(|p| p["type"] == "tool_result")
    {
        return false;
    }
    !text.is_some_and(|s| {
        s.starts_with("<command-name>")
            || s.starts_with("<local-command-")
            || s.starts_with("<wake")
            || s.starts_with("[Request interrupted")
    })
}

/// Returns the line timestamp when a turn-boundary mark may be emitted from this
/// line: only main-session transcripts count, and sidechain rows are skipped.
fn mark_ts(is_subagent: bool, value: &Value, line_ts: Option<i64>) -> Option<i64> {
    if is_subagent || value["isSidechain"] == true {
        return None;
    }
    line_ts
}

/// Parses newly appended JSONL lines for a Claude Code main or subagent transcript.
pub fn parse_transcript_lines(
    path: &Path,
    lines: &[(u64, u64, String)],
    mtime_ms: i64,
    is_subagent: bool,
    parent_hint: Option<&str>,
    route: &RouteInfo,
    registry: Option<&RegistryEntry>,
    tracker: &mut TrackerState,
) -> ScanOutput {
    let mut out = ScanOutput::default();
    if lines.is_empty() {
        return out;
    }

    let file_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("claude-session");

    let mut session_id = if is_subagent {
        format!("{}:sub:{file_stem}", parent_hint.unwrap_or("claude"))
    } else {
        file_stem.to_string()
    };
    let mut parent_session_id = is_subagent.then(|| parent_hint.map(str::to_string)).flatten();

    let prev_meta = tracker.session_meta.get(&session_id).cloned().unwrap_or_default();
    let mut cwd = prev_meta.cwd.or_else(|| registry.and_then(|r| r.cwd.clone()));
    let mut title = prev_meta.title;
    let mut title_priority: u8 = if title.is_some() { 2 } else { 3 };
    let mut model = prev_meta.model;
    let mut client_surface = prev_meta
        .client_surface
        .or_else(|| registry.and_then(|r| r.client_surface()));
    let mut compacted = prev_meta.compacted;
    let mut rate_limited = false;
    let mut active_tools: BTreeSet<String> = prev_meta.active_tools.into_iter().collect();
    let mut last_duration_ms = prev_meta.last_duration_ms;

    let mut status = SessionStatus::Running;
    let mut activity = "Claude Code 会话活动中".to_string();
    let mut latest_ts_ms = mtime_ms;
    let mut request_at_ms: [Option<i64>; 2] = [None, None];
    let mut open_tool_ids: Vec<(String, String)> = Vec::new();

    for (line_no, _byte_offset, raw) in lines {
        let Ok(val) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        if is_request_copy(&val) {
            continue;
        }
        if let Some(sid) = val["sessionId"].as_str().filter(|s| !s.is_empty()) {
            if is_subagent {
                parent_session_id.get_or_insert_with(|| sid.to_string());
            } else {
                session_id = sid.to_string();
            }
        }
        if let Some(c) = val["cwd"].as_str().filter(|s| !s.is_empty()) {
            cwd = Some(c.to_string());
        }
        if let Some(ep) = val["entrypoint"].as_str().filter(|s| !s.is_empty()) {
            client_surface = entrypoint_to_surface(Some(ep), None);
        }

        let line_ts = val["timestamp"]
            .as_str()
            .and_then(parse_rfc3339_ms)
            .or_else(|| val["timestamp"].as_i64());
        if let Some(ts) = line_ts {
            latest_ts_ms = latest_ts_ms.max(ts);
        }
        let chain = usize::from(val["isSidechain"] == true);

        match val["type"].as_str().unwrap_or("") {
            "custom-title" => {
                if let Some(t) = val["customTitle"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    title = Some(t.to_string());
                    title_priority = 0;
                }
            }
            "ai-title" if title_priority >= 1 => {
                if let Some(t) = val["aiTitle"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    title = Some(t.to_string());
                    title_priority = 1;
                }
            }
            "system" => {
                let sub = val["subtype"].as_str().unwrap_or("");
                if sub == "compact_boundary" {
                    compacted = true;
                    activity = "上下文已压缩 (compacted)".to_string();
                    if let Some(ts) = mark_ts(is_subagent, &val, line_ts) {
                        out.marks.push(UsageMark::compaction(AgentKind::ClaudeCode, session_id.clone(), ts));
                    }
                } else if matches!(sub, "turn_duration" | "stop_hook_summary") {
                    if let Some(ms) = val["durationMs"].as_u64() {
                        last_duration_ms = Some(ms);
                    }
                    status = SessionStatus::Done;
                    active_tools.clear();
                    activity = "Claude Code 回合已完成".to_string();
                }
            }
            "user" => {
                if let Some(ts) = line_ts {
                    request_at_ms[chain] = Some(ts);
                }
                let is_prompt = is_claude_prompt(&val);
                if is_prompt {
                    if let Some(ts) = mark_ts(is_subagent, &val, line_ts) {
                        out.marks.push(UsageMark::prompt(AgentKind::ClaudeCode, session_id.clone(), ts));
                    }
                }
                if title_priority >= 2 && is_prompt {
                    if let Some(prompt_text) = extract_user_text(&val) {
                        let snippet: String = prompt_text.chars().take(60).collect();
                        if !snippet.is_empty() {
                            title = Some(snippet);
                            title_priority = 2;
                        }
                    }
                }
                if let Some(blocks) = val["message"]["content"].as_array() {
                    let mut had_result = false;
                    for block in blocks.iter().filter(|b| b["type"] == "tool_result") {
                        had_result = true;
                        if let Some(tid) = block["tool_use_id"].as_str() {
                            if let Some(pos) = open_tool_ids.iter().position(|(id, _)| id == tid) {
                                let (_, name) = open_tool_ids.remove(pos);
                                active_tools.remove(&name);
                            }
                        }
                    }
                    if had_result && val["mcpMeta"]["_meta"]["claude/endTurn"] == true {
                        status = SessionStatus::Done;
                        activity = "Claude Code 回合已完成".to_string();
                    }
                }
            }
            "assistant" => {
                let message = &val["message"];
                if val["isApiErrorMessage"] == true {
                    let err_kind = val["error"].as_str().unwrap_or("api_error");
                    rate_limited |= matches!(err_kind, "rate_limit" | "billing_error");
                    status = SessionStatus::Error;
                    activity = format!("Claude API 错误 ({err_kind})");
                    continue;
                }
                if let Some(m) = message["model"]
                    .as_str()
                    .filter(|m| !m.is_empty() && *m != "<synthetic>")
                {
                    model = Some(m.to_string());
                }
                let mut asked_user = false;
                let mut call_tools: Vec<String> = Vec::new();
                if let Some(blocks) = message["content"].as_array() {
                    for block in blocks.iter().filter(|b| b["type"] == "tool_use") {
                        let name = block["name"].as_str().unwrap_or("tool").to_string();
                        if name == "AskUserQuestion" {
                            asked_user = true;
                        }
                        if let Some(id) = block["id"].as_str() {
                            open_tool_ids.push((id.to_string(), name.clone()));
                        }
                        active_tools.insert(name.clone());
                        if !call_tools.contains(&name) {
                            call_tools.push(name.clone());
                        }
                        activity = format!("调用工具: {name}");
                    }
                }
                if asked_user {
                    status = SessionStatus::WaitingInput;
                    activity = "等待用户输入 (AskUserQuestion)".to_string();
                } else if matches!(message["stop_reason"].as_str(), Some("end_turn" | "stop_sequence")) {
                    status = SessionStatus::Done;
                    active_tools.clear();
                    activity = "Claude Code 回合已完成".to_string();
                } else {
                    status = SessionStatus::Running;
                    if active_tools.is_empty() {
                        activity = "Claude Code 正在生成响应".to_string();
                    }
                }
                let duration_ms = line_ts
                    .zip(request_at_ms[chain])
                    .and_then(|(end, start)| (end > start).then_some((end - start) as u64));
                if let Some(dur) = duration_ms {
                    last_duration_ms = Some(dur);
                }
                if let Some(usage) = extract_usage_delta(
                    &val,
                    &session_id,
                    file_stem,
                    *line_no,
                    line_ts.unwrap_or(mtime_ms),
                    cwd.as_deref(),
                    model.as_deref(),
                    route,
                    duration_ms,
                    compacted,
                    call_tools,
                    tracker,
                ) {
                    out.usages.push(usage);
                }
            }
            "result" => {
                status = SessionStatus::Done;
                active_tools.clear();
                if let Some(ms) = val["duration_ms"].as_u64() {
                    last_duration_ms = Some(ms);
                }
                activity = "Claude Code 回合已完成".to_string();
            }
            _ => {}
        }
    }

    let pid = registry.and_then(|r| r.pid);
    if let Some(reg_status) = registry.and_then(|r| r.status) {
        if !rate_limited {
            status = reg_status.to_session_status();
        }
    }

    let active_tools_vec: Vec<String> = active_tools.into_iter().collect();
    let meta = tracker.session_meta.entry(session_id.clone()).or_default();
    meta.cwd = cwd.clone();
    meta.title = title.clone();
    meta.model = model.clone();
    meta.model_provider = Some(route.provider.clone());
    meta.is_local_free = route.is_local_free;
    meta.client_surface = client_surface.clone();
    meta.parent_session_id = parent_session_id.clone();
    meta.compacted = compacted;
    meta.rate_limited = rate_limited;
    meta.active_tools = active_tools_vec.clone();
    meta.last_duration_ms = last_duration_ms;

    let mut delta = SessionDelta::new(AgentKind::ClaudeCode, session_id, status, activity, latest_ts_ms);
    delta.cwd = cwd;
    delta.pid = pid;
    delta.title_hint = title;
    delta.parent_session_id = parent_session_id;
    delta.client_surface = client_surface;
    delta.model = model;
    delta.compacted = compacted;
    delta.rate_limited = rate_limited;
    delta.active_tools = active_tools_vec;
    delta.last_duration_ms = last_duration_ms;
    out.sessions.push(delta);
    out
}

fn extract_user_text(value: &Value) -> Option<String> {
    let content = &value["message"]["content"];
    let raw = content.as_str().or_else(|| {
        content.as_array().and_then(|parts| {
            parts.iter().find(|p| p["type"] == "text").and_then(|p| p["text"].as_str())
        })
    })?;
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}
