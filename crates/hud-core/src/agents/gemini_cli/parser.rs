use crate::agents::common::{make_event_key, parse_rfc3339_ms, project_from_cwd, u64_at};
use crate::agents::types::{ScanOutput, SessionDelta, TrackerState, UsageDelta};
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const MAX_CHAT_JSON_BYTES: u64 = 16 * 1024 * 1024;
const ACTIVE_WINDOW_MS: i64 = 10 * 60 * 1000;

/// Extracts text from a Gemini CLI message `content` field, which may be a plain
/// string or an array of part objects (`[{ "text": "..." }]`).
fn extract_message_text(content: &Value) -> Option<String> {
    if let Some(s) = content.as_str() {
        let t = s.trim();
        return (!t.is_empty()).then(|| t.to_string());
    }
    let parts = content.as_array()?;
    let joined = parts
        .iter()
        .filter_map(|p| p.as_str().or_else(|| p["text"].as_str()))
        .collect::<Vec<_>>()
        .join("\n");
    let t = joined.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn parse_timestamp_ms(val: &Value) -> Option<i64> {
    val.as_str()
        .and_then(parse_rfc3339_ms)
        .or_else(|| val.as_i64().filter(|n| *n > 0))
}

/// Parses a Gemini CLI chat JSON file (`~/.gemini/tmp/<project-hash>/chats/session-*.json`)
/// into a `SessionDelta` and per-message `UsageDelta`s with deterministic `event_key`s.
pub fn parse_chat_value(
    val: &Value,
    file_stem: &str,
    cwd: Option<String>,
    fallback_mtime_ms: i64,
    now_ms: i64,
    tracker: &mut TrackerState,
) -> Option<ScanOutput> {
    if !val.is_object() {
        return None;
    }
    let session_id = val["sessionId"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(file_stem)
        .to_string();
    let project_hash = val["projectHash"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let start_ms = parse_timestamp_ms(&val["startTime"]);
    let mut updated_ms = parse_timestamp_ms(&val["lastUpdated"])
        .or(start_ms)
        .unwrap_or(fallback_mtime_ms);

    let mut title = val["summary"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let messages = val["messages"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut out = ScanOutput::default();

    let mut latest_model: Option<String> = None;
    let mut active_tools = BTreeSet::new();
    let mut awaiting_approval = false;
    let mut rate_limited = false;
    let mut last_error: Option<String> = None;
    let mut last_user_ts_ms: Option<i64> = None;
    let mut last_duration_ms: Option<u64> = None;
    let mut last_msg_kind: Option<&str> = None;

    for (idx, msg) in messages.iter().enumerate() {
        let msg_type = msg["type"]
            .as_str()
            .or_else(|| msg["role"].as_str())
            .unwrap_or("");
        let msg_ts = parse_timestamp_ms(&msg["timestamp"]);
        if let Some(ts) = msg_ts {
            updated_ms = updated_ms.max(ts);
        }

        match msg_type {
            "user" => {
                last_msg_kind = Some("user");
                last_user_ts_ms = msg_ts;
                if title.is_none() {
                    if let Some(text) = extract_message_text(&msg["content"]) {
                        let snippet: String = text.chars().take(60).collect();
                        if !snippet.is_empty() {
                            title = Some(snippet);
                        }
                    }
                }
            }
            "gemini" | "model" | "assistant" => {
                last_msg_kind = Some("gemini");
                active_tools.clear();
                awaiting_approval = false;

                if let Some(m) = msg["model"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    latest_model = Some(m.to_string());
                }

                let mut call_tools: Vec<String> = Vec::new();
                if let Some(calls) = msg["toolCalls"].as_array() {
                    for call in calls {
                        let tool_name = call["name"]
                            .as_str()
                            .or_else(|| call["displayName"].as_str())
                            .unwrap_or("tool");
                        if !call_tools.contains(&tool_name.to_string()) {
                            call_tools.push(tool_name.to_string());
                        }
                        let call_status = call["status"].as_str().unwrap_or("");
                        match call_status {
                            "awaiting_approval" | "confirming" => {
                                awaiting_approval = true;
                                active_tools.insert(tool_name.to_string());
                            }
                            "executing" | "scheduled" | "validating" | "in_progress" => {
                                active_tools.insert(tool_name.to_string());
                            }
                            "error" => {
                                last_error = Some(format!("工具失败: {tool_name}"));
                            }
                            _ => {}
                        }
                    }
                }

                let duration_ms = msg_ts
                    .zip(last_user_ts_ms)
                    .and_then(|(end, start)| (end > start).then_some((end - start) as u64));
                if let Some(d) = duration_ms {
                    last_duration_ms = Some(d);
                }

                if let Some(tokens) = msg.get("tokens").filter(|t| t.is_object()) {
                    let raw_input = u64_at(tokens, &["input"]).unwrap_or(0);
                    let output = u64_at(tokens, &["output"]).unwrap_or(0);
                    let cached = u64_at(tokens, &["cached"]).unwrap_or(0);
                    let thoughts = u64_at(tokens, &["thoughts"]).unwrap_or(0);
                    let tool_tok = u64_at(tokens, &["tool"]).unwrap_or(0);
                    // In Gemini CLI `input` is promptTokenCount which includes `cached`.
                    let fresh_input = if raw_input >= cached {
                        raw_input - cached
                    } else {
                        raw_input
                    }
                    .saturating_add(tool_tok);

                    if fresh_input + output + thoughts + cached > 0 {
                        let msg_id = msg["id"].as_str().filter(|s| !s.is_empty());
                        let event_key = make_event_key(
                            AgentKind::GeminiCli,
                            &session_id,
                            msg_id,
                            file_stem,
                            (idx + 1) as u64,
                        );
                        if tracker.seen_ids.insert(event_key.clone()) {
                            let model = latest_model
                                .clone()
                                .unwrap_or_else(|| "gemini-2.5-pro".to_string());
                            out.usages.push(UsageDelta { tools: call_tools.clone(),
                                event_key,
                                timestamp_ms: msg_ts.unwrap_or(updated_ms),
                                agent: AgentKind::GeminiCli,
                                session_id: session_id.clone(),
                                project: project_from_cwd(AgentKind::GeminiCli, cwd.as_deref()),
                                model,
                                input_tokens: fresh_input,
                                output_tokens: output,
                                reasoning_tokens: thoughts,
                                cache_read_tokens: cached,
                                cache_write_tokens: 0,
                                model_provider: Some("google".to_string()),
                                is_local_free: false,
                                duration_ms,
                                context_window: None,
                                compacted: false,
                            });
                        }
                    }
                }
            }
            "error" => {
                last_msg_kind = Some("error");
                let text = extract_message_text(&msg["content"]).unwrap_or_default();
                let lower = text.to_ascii_lowercase();
                if lower.contains("429")
                    || lower.contains("resource_exhausted")
                    || lower.contains("rate limit")
                    || lower.contains("quota")
                {
                    rate_limited = true;
                }
                last_error = Some(if text.is_empty() {
                    "Gemini CLI 错误".to_string()
                } else {
                    text.chars().take(80).collect()
                });
            }
            _ => {}
        }
    }

    let tools_vec: Vec<String> = active_tools.into_iter().collect();
    let is_recent = (now_ms - updated_ms).abs() <= ACTIVE_WINDOW_MS;
    let (status, activity) = if awaiting_approval {
        (
            SessionStatus::WaitingApproval,
            format!("等待工具审批: {}", tools_vec.join(", ")),
        )
    } else if rate_limited {
        (
            SessionStatus::Error,
            last_error.unwrap_or_else(|| "Gemini API 限流 (429)".to_string()),
        )
    } else if last_msg_kind == Some("error") {
        (
            SessionStatus::Error,
            last_error.unwrap_or_else(|| "Gemini CLI 回合错误".to_string()),
        )
    } else if !tools_vec.is_empty() {
        (
            SessionStatus::Running,
            format!("调用工具: {}", tools_vec.join(", ")),
        )
    } else if last_msg_kind == Some("user") && is_recent {
        (
            SessionStatus::Running,
            "Gemini CLI 正在生成响应".to_string(),
        )
    } else if is_recent {
        (SessionStatus::Done, "Gemini CLI 回合已完成".to_string())
    } else {
        (SessionStatus::Idle, "Gemini CLI 会话空闲".to_string())
    };

    let mut delta = SessionDelta::new(
        AgentKind::GeminiCli,
        format!("gemini:{session_id}"),
        status,
        activity,
        updated_ms,
    );
    delta.cwd = cwd;
    delta.title_hint = title.or_else(|| project_hash.map(|h| format!("Gemini · {}", &h[..h.len().min(8)])));
    delta.model = latest_model;
    delta.client_surface = Some("CLI".to_string());
    delta.rate_limited = rate_limited;
    delta.active_tools = tools_vec;
    delta.last_duration_ms = last_duration_ms;
    out.sessions.push(delta);

    Some(out)
}

/// Reads and parses a Gemini CLI chat JSON file from disk if within size bounds.
pub fn parse_chat_file(
    path: &Path,
    cwd: Option<String>,
    mtime_ms: i64,
    now_ms: i64,
    tracker: &mut TrackerState,
) -> Option<ScanOutput> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_CHAT_JSON_BYTES {
        return None;
    }
    let raw = fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let file_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("gemini-session");
    parse_chat_value(&val, file_stem, cwd, mtime_ms, now_ms, tracker)
}
