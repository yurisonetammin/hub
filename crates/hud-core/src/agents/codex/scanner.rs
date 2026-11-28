//! Incremental Codex rollout file scanner & session reducer.
use super::providers::{classify_provider, load_home_config, CodexProvider};
use super::transcript::{
    discover_rollout_files, extract_tool_event, extract_user_prompt, is_compacted_line,
    is_inherited_line, parse_session_meta, read_rollout_lines, rollout_segment, ToolEvent,
};
use super::usage::{meter_token_count, CallTiming, MeterContext};
use crate::agents::common::{file_mtime_ms, parse_rfc3339_ms};
use crate::agents::types::{ScanOutput, SessionDelta, TrackerState, UsageMark};

mod support;
use support::{attach_subagent_counts, is_usage_limit_error};
use crate::protocol::{AgentKind, SessionSource, SessionStatus};
use serde_json::Value;
use std::path::Path;

const SCAN_MAX_DAYS: usize = 14;
const SCAN_MAX_AGE_SECS: u64 = 7 * 24 * 3600;
const MAX_ACTIVE_TOOLS: usize = 8;

/// Scans a single `CODEX_HOME` directory (also callable directly in tests).
pub fn scan_codex_home(
    codex_home: &Path,
    now_ms: i64,
    tracker: &mut TrackerState,
    output: &mut ScanOutput,
) {
    let (default_provider, configured_providers) = load_home_config(codex_home);
    let files = discover_rollout_files(codex_home, SCAN_MAX_DAYS, Some(SCAN_MAX_AGE_SECS));
    for path in files {
        scan_rollout_file(
            &path,
            default_provider.as_deref(),
            &configured_providers,
            now_ms,
            tracker,
            output,
        );
    }
    attach_subagent_counts(tracker, &mut output.sessions);
}

/// Scans a single Codex rollout file incrementally (or once if `.zst`).
pub fn scan_rollout_file(
    path: &Path,
    default_provider: Option<&str>,
    configured_providers: &[CodexProvider],
    now_ms: i64,
    tracker: &mut TrackerState,
    output: &mut ScanOutput,
) {
    let segment = rollout_segment(path).to_string();
    if segment.is_empty() {
        return;
    }
    let lines = read_rollout_lines(path, tracker);
    if lines.is_empty() {
        return;
    }
    let file_key = path.to_string_lossy().into_owned();
    let mtime_ms = file_mtime_ms(path);
    let fallback_id = segment.trim_end_matches(".jsonl").to_string();

    let sid_kv = format!("codex:sid:{file_key}");
    let inh_kv = format!("codex:inh:{file_key}");
    let internal_kv = format!("codex:internal:{file_key}");

    let mut session_id = tracker
        .custom_kv
        .get(&sid_kv)
        .cloned()
        .unwrap_or(fallback_id);
    let mut inherited_through = tracker
        .custom_kv
        .get(&inh_kv)
        .and_then(|s| s.parse::<u64>().ok());
    let mut is_internal = tracker.custom_kv.get(&internal_kv).is_some_and(|v| v == "1");

    let mut timing = CallTiming::load(tracker, &file_key);
    let mut status = SessionStatus::Running;
    let mut activity = "Codex 会话运行中".to_string();
    let mut last_event_ms = mtime_ms;
    let mut open_tools: Vec<(Option<String>, String)> = Vec::new();
    let mut saw_meaningful = false;

    let mut emit_marks = support::marks_enabled(tracker, &session_id, is_internal);
    let pend_kv = support::pending_tools_key(&file_key);
    let mut pending_tools = support::load_pending_tools(tracker, &pend_kv);

    for (line_no, _offset, raw) in lines {
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        if let Some(ts) = val["timestamp"].as_str().and_then(parse_rfc3339_ms) {
            last_event_ms = last_event_ms.max(ts);
        }

        if let Some(parsed) = parse_session_meta(&val) {
            if let Some(id) = parsed.session_id {
                session_id = id;
                tracker.custom_kv.insert(sid_kv.clone(), session_id.clone());
            }
            if let Some(ord) = parsed.inherited_through {
                inherited_through = Some(ord);
                tracker.custom_kv.insert(inh_kv.clone(), ord.to_string());
            }
            if parsed.is_internal {
                is_internal = true;
                tracker.custom_kv.insert(internal_kv.clone(), "1".to_string());
            }
            let meta = tracker.session_meta.entry(session_id.clone()).or_default();
            if parsed.cwd.is_some() {
                meta.cwd = parsed.cwd;
            }
            if parsed.model_provider.is_some() {
                let (norm_prov, local_free) = classify_provider(
                    parsed.model_provider.as_deref(),
                    default_provider,
                    configured_providers,
                );
                meta.model_provider = norm_prov;
                meta.is_local_free = local_free;
            }
            if parsed.client_surface.is_some() {
                meta.client_surface = parsed.client_surface;
            }
            if parsed.parent_session_id.is_some() {
                meta.parent_session_id = parsed.parent_session_id;
            }
            if parsed.is_subagent || meta.parent_session_id.is_some() {
                emit_marks = false;
            }
            if meta.title.is_none() {
                if let Some(agent_name) = parsed.agent_name {
                    meta.title = Some(agent_name);
                }
            }
            saw_meaningful = true;
            continue;
        }

        let inherited = is_inherited_line(&val, inherited_through);
        if !inherited {
            timing.observe_line(&val);
        }

        if is_compacted_line(&val) && !inherited {
            let meta = tracker.session_meta.entry(session_id.clone()).or_default();
            meta.compacted = true;
            activity = "上下文已压缩 (compacted)".to_string();
            if emit_marks {
                if let Some(ts) = val["timestamp"].as_str().and_then(parse_rfc3339_ms) {
                    output.marks.push(UsageMark::compaction(AgentKind::Codex, session_id.clone(), ts));
                }
            }
            saw_meaningful = true;
            continue;
        }

        if val["type"] == "turn_context" {
            if let Some(model) = val["payload"]["model"].as_str().filter(|s| !s.is_empty()) {
                let meta = tracker.session_meta.entry(session_id.clone()).or_default();
                meta.model = Some(model.to_owned());
                saw_meaningful = true;
            }
            continue;
        }

        if !inherited {
            if let Some(prompt) = extract_user_prompt(&val) {
                let meta = tracker.session_meta.entry(session_id.clone()).or_default();
                if meta.title.is_none() {
                    meta.title = Some(prompt);
                }
                saw_meaningful = true;
            }
        }

        if !inherited {
            if let Some(ev) = extract_tool_event(&val) {
                match ev {
                    ToolEvent::Start { call_id, name } => {
                        status = if matches!(
                            name.as_str(),
                            "request_user_input" | "request_user_input_async"
                        ) {
                            SessionStatus::WaitingInput
                        } else {
                            SessionStatus::Running
                        };
                        activity = format!("调用工具: {name}");
                        open_tools.push((call_id, name.clone()));
                        pending_tools.push(name);
                    }
                    ToolEvent::End { call_id } => {
                        if let Some(cid) = call_id {
                            open_tools.retain(|(id, _)| id.as_deref() != Some(cid.as_str()));
                        } else {
                            open_tools.pop();
                        }
                    }
                }
                saw_meaningful = true;
                continue;
            }
        }

        if val["type"] == "event_msg" && val["payload"]["type"] == "token_count" {
            let meta_snap = tracker.session_meta.get(&session_id).cloned().unwrap_or_default();
            let meter_ctx = MeterContext {
                segment: &segment,
                line_no,
                session_id: &session_id,
                cwd: meta_snap.cwd.as_deref(),
                model: meta_snap.model.as_deref().unwrap_or("gpt-5-codex"),
                provider_id: meta_snap.model_provider.as_deref(),
                default_provider,
                configured_providers,
                compacted: meta_snap.compacted,
                inherited,
                fallback_ts_ms: last_event_ms,
            };
            if let Some(outcome) = meter_token_count(&val, &meter_ctx, &mut timing, tracker) {
                let meta = tracker.session_meta.entry(session_id.clone()).or_default();
                if outcome.context_window.is_some() {
                    meta.context_window = outcome.context_window;
                }
                if outcome.duration_ms.is_some() {
                    meta.last_duration_ms = outcome.duration_ms;
                }
                if let Some(mut delta) = outcome.usage {
                    if !pending_tools.is_empty() {
                        // Dedupe while preserving first-seen order.
                        let mut tools: Vec<String> = Vec::new();
                        for name in std::mem::take(&mut pending_tools) {
                            if !tools.contains(&name) {
                                tools.push(name);
                            }
                        }
                        delta.tools = tools;
                    }
                    output.usages.push(delta);
                }
                saw_meaningful = true;
            }
            continue;
        }

        if val["type"] == "event_msg" && !inherited {
            match val["payload"]["type"].as_str().unwrap_or("") {
                "task_started" => {
                    status = SessionStatus::Running;
                    activity = "Codex 开始执行回合".to_string();
                    open_tools.clear();
                    if emit_marks {
                        if let Some(ts) = val["timestamp"].as_str().and_then(parse_rfc3339_ms) {
                            output.marks.push(UsageMark::prompt(AgentKind::Codex, session_id.clone(), ts));
                        }
                    }
                    saw_meaningful = true;
                }
                "task_complete" => {
                    open_tools.clear();
                    let err = &val["payload"]["error"];
                    let has_err = !err.is_null() && err.as_str() != Some("");
                    if has_err {
                        if is_usage_limit_error(err) {
                            let meta = tracker.session_meta.entry(session_id.clone()).or_default();
                            meta.rate_limited = true;
                            activity = "Codex 达到速率限制 (429)".to_string();
                        } else {
                            activity = "Codex 回合执行失败".to_string();
                        }
                        status = SessionStatus::Error;
                    } else {
                        status = SessionStatus::Done;
                        activity = "Codex 回合已完成".to_string();
                    }
                    saw_meaningful = true;
                }
                "turn_aborted" => {
                    open_tools.clear();
                    status = SessionStatus::Done;
                    activity = "Codex 回合已中断".to_string();
                    saw_meaningful = true;
                }
                _ => {}
            }
        }
    }

    timing.save(tracker, &file_key);
    if pending_tools.is_empty() {
        tracker.custom_kv.remove(&pend_kv);
    } else if let Ok(s) = serde_json::to_string(&pending_tools) {
        tracker.custom_kv.insert(pend_kv, s);
    }
    if is_internal || !saw_meaningful {
        return;
    }

    let meta = tracker.session_meta.entry(session_id.clone()).or_default();
    let mut tools: Vec<String> = Vec::new();
    for (_, name) in &open_tools {
        if !tools.contains(name) && tools.len() < MAX_ACTIVE_TOOLS {
            tools.push(name.clone());
        }
    }
    meta.active_tools = tools.clone();

    let mut delta = SessionDelta::new(
        AgentKind::Codex,
        session_id.clone(),
        status,
        activity,
        last_event_ms.min(now_ms),
    );
    delta.source = SessionSource::LogWatcher;
    delta.cwd = meta.cwd.clone();
    delta.title_hint = meta.title.clone();
    delta.parent_session_id = meta.parent_session_id.clone();
    delta.client_surface = meta.client_surface.clone();
    delta.model = meta.model.clone();
    delta.context_window = meta.context_window;
    delta.compacted = meta.compacted;
    delta.rate_limited = meta.rate_limited;
    delta.active_tools = tools;
    delta.last_duration_ms = meta.last_duration_ms;
    output.sessions.push(delta);
}

