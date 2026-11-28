//! CodeBuddy / CodeBuddy CN / WorkBuddy JSONL session & subagent transcript parser.
use super::items::{clean_title, detect_client_surface, interpret_line, non_empty, BuddyLineItem};
use super::limits::{is_generic_rate_limit, parse_limit_hit};
use super::usage::extract_usage;
use crate::agents::common::{
    file_mtime_ms, make_event_key, parse_rfc3339_ms, project_from_cwd,
    read_jsonl_incremental_with_offsets,
};
use crate::agents::types::{ScanOutput, SessionDelta, TrackerState, UsageDelta};
use crate::protocol::{AgentKind, SessionSource, SessionStatus};
use serde_json::Value;
use std::path::Path;

pub fn parse_jsonl_file(
    agent: AgentKind,
    path: &Path,
    tracker: &mut TrackerState,
    out: &mut ScanOutput,
) {
    let lines = read_jsonl_incremental_with_offsets(path, tracker);
    if lines.is_empty() {
        return;
    }

    let mtime_ms = file_mtime_ms(path);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("buddy-session")
        .to_owned();
    let is_subagent = path
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|n| n == "subagents");
    let parent_from_path = is_subagent
        .then(|| {
            path.parent()
                .and_then(Path::parent)
                .and_then(Path::file_name)
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .flatten();

    let prefix = agent.cli_arg();
    let mut raw_session = stem.clone();
    let mut session_id = if is_subagent {
        let p = parent_from_path.as_deref().unwrap_or(&stem);
        format!("{prefix}:{p}:subagent:{stem}")
    } else {
        format!("{prefix}:{stem}")
    };
    let mut parent_session_id = is_subagent.then(|| {
        let p = parent_from_path.as_deref().unwrap_or(&stem);
        format!("{prefix}:{p}")
    });

    let mut latest_ts = mtime_ms;
    let mut status = SessionStatus::Running;
    let mut activity = format!("{} 会话活动中", agent.label());
    let mut saw_meaningful = false;

    for (line_no, _offset, line) in &lines {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        saw_meaningful = true;

        if is_subagent {
            let parent = parent_from_path
                .clone()
                .or_else(|| non_empty(&v["sessionId"]).map(str::to_owned))
                .unwrap_or_else(|| stem.clone());
            raw_session = format!("{parent}:subagent:{stem}");
            session_id = format!("{prefix}:{raw_session}");
            parent_session_id = Some(format!("{prefix}:{parent}"));
        } else if let Some(sid) = non_empty(&v["sessionId"]) {
            raw_session = sid.to_owned();
            session_id = format!("{prefix}:{raw_session}");
        }

        let line_ts = parse_timestamp_ms(&v["timestamp"]);
        if let Some(ts) = line_ts {
            latest_ts = latest_ts.max(ts);
        }

        let meta = tracker.session_meta.entry(session_id.clone()).or_default();
        if parent_session_id.is_some() {
            meta.parent_session_id = parent_session_id.clone();
        }
        if meta.cwd.is_none() {
            if let Some(cwd) = non_empty(&v["cwd"]) {
                meta.cwd = Some(cwd.to_owned());
            }
        }
        if meta.client_surface.is_none() {
            if let Some(surface) = detect_client_surface(&v) {
                meta.client_surface = Some(surface);
            }
        }

        // Ranked title extraction: custom-title (0) > ai-title (1) > topic (2) > user prompt (3).
        for (rank, kind, field) in [
            (0u8, "custom-title", "customTitle"),
            (1u8, "ai-title", "aiTitle"),
            (2u8, "topic", "topic"),
        ] {
            if v["type"] == kind {
                if let Some(cleaned) = non_empty(&v[field]).and_then(clean_title) {
                    apply_ranked_title(tracker, &session_id, rank, cleaned);
                }
            }
        }

        apply_line_activity(agent, &v, &session_id, tracker, &mut status, &mut activity);

        if let Some(parsed) = extract_usage(agent, &v) {
            record_parsed_usage(
                agent,
                &session_id,
                &raw_session,
                &stem,
                *line_no,
                line_ts.unwrap_or(mtime_ms),
                parsed,
                tracker,
                out,
            );
        } else {
            check_rate_limit(
                agent,
                &v,
                &session_id,
                line_ts.or(Some(mtime_ms)),
                tracker,
                &mut status,
                &mut activity,
            );
        }
    }

    if !saw_meaningful {
        return;
    }

    let meta = tracker.session_meta.entry(session_id.clone()).or_default();
    let mut delta = SessionDelta::new(agent, session_id, status, activity, latest_ts);
    delta.cwd = meta.cwd.clone();
    delta.title_hint = meta.title.clone();
    delta.source = SessionSource::LogWatcher;
    delta.parent_session_id = meta.parent_session_id.clone();
    delta.client_surface = meta.client_surface.clone();
    delta.model = meta.model.clone();
    delta.rate_limited = meta.rate_limited;
    delta.active_tools = meta.active_tools.clone();
    out.sessions.push(delta);
}

fn apply_line_activity(
    agent: AgentKind,
    v: &Value,
    session_id: &str,
    tracker: &mut TrackerState,
    status: &mut SessionStatus,
    activity: &mut String,
) {
    match interpret_line(v) {
        BuddyLineItem::UserPrompt { text, is_prompt } => {
            if is_prompt {
                if let Some(cleaned) = clean_title(&text) {
                    apply_ranked_title(tracker, session_id, 3, cleaned);
                }
                *status = SessionStatus::Running;
                *activity = format!("{} 正在处理请求", agent.label());
            }
        }
        BuddyLineItem::AssistantText { completed, .. } => {
            let meta = tracker.session_meta.entry(session_id.to_owned()).or_default();
            if completed && meta.active_tools.is_empty() {
                *status = SessionStatus::Done;
                *activity = format!("{} 回合已完成", agent.label());
            } else {
                *status = SessionStatus::Running;
                *activity = format!("{} 正在生成响应", agent.label());
            }
        }
        BuddyLineItem::ToolCall { name, .. } => {
            let meta = tracker.session_meta.entry(session_id.to_owned()).or_default();
            if !meta.active_tools.contains(&name) {
                meta.active_tools.push(name.clone());
            }
            *status = SessionStatus::Running;
            *activity = format!("调用工具: {name}");
        }
        BuddyLineItem::ToolResult { name, .. } => {
            let meta = tracker.session_meta.entry(session_id.to_owned()).or_default();
            if let Some(tool_name) = name {
                meta.active_tools.retain(|t| t != &tool_name);
            } else {
                meta.active_tools.pop();
            }
            *status = SessionStatus::Running;
            *activity = format!("{} 工具执行完成", agent.label());
        }
        BuddyLineItem::Reasoning => {
            *status = SessionStatus::Running;
            *activity = format!("{} 思考中", agent.label());
        }
        BuddyLineItem::Other => {}
    }
}

fn record_parsed_usage(
    agent: AgentKind,
    session_id: &str,
    raw_session: &str,
    stem: &str,
    line_no: u64,
    ts: i64,
    parsed: super::usage::ParsedUsage,
    tracker: &mut TrackerState,
    out: &mut ScanOutput,
) {
    let meta = tracker.session_meta.entry(session_id.to_owned()).or_default();
    if parsed.model != "Unknown" {
        meta.model = Some(parsed.model.clone());
    }
    if parsed.model_provider.is_some() {
        meta.model_provider = parsed.model_provider.clone();
    }
    meta.is_local_free = parsed.is_local_free;
    let cwd_opt = meta.cwd.clone();
    if let Some(route) = parsed.model_provider.as_deref() {
        tracker
            .custom_kv
            .insert(format!("wb_route:{session_id}"), route.to_owned());
    }

    let total = parsed.input_tokens
        + parsed.output_tokens
        + parsed.reasoning_tokens
        + parsed.cache_read_tokens
        + parsed.cache_write_tokens;
    if total == 0 {
        return;
    }
    let event_key = make_event_key(
        agent,
        raw_session,
        parsed.stable_id.as_deref(),
        stem,
        line_no,
    );
    out.usages.push(UsageDelta { tools: Vec::new(),
        event_key,
        timestamp_ms: ts,
        agent,
        session_id: session_id.to_owned(),
        project: project_from_cwd(agent, cwd_opt.as_deref()),
        model: parsed.model,
        input_tokens: parsed.input_tokens,
        output_tokens: parsed.output_tokens,
        reasoning_tokens: parsed.reasoning_tokens,
        cache_read_tokens: parsed.cache_read_tokens,
        cache_write_tokens: parsed.cache_write_tokens,
        model_provider: parsed.model_provider,
        is_local_free: parsed.is_local_free,
        duration_ms: None,
        context_window: None,
        compacted: false,
    });
}

fn check_rate_limit(
    agent: AgentKind,
    v: &Value,
    session_id: &str,
    observed_ms: Option<i64>,
    tracker: &mut TrackerState,
    status: &mut SessionStatus,
    activity: &mut String,
) {
    let last_model = tracker
        .session_meta
        .get(session_id)
        .and_then(|m| m.model.clone());
    let last_route = tracker.custom_kv.get(&format!("wb_route:{session_id}")).cloned();
    let last_call = last_model.as_deref().map(|m| (m, last_route.as_deref()));
    if let Some(hit) = parse_limit_hit(v, observed_ms, last_call) {
        let meta = tracker.session_meta.entry(session_id.to_owned()).or_default();
        meta.rate_limited = true;
        *status = SessionStatus::Error;
        *activity = hit.activity_summary();
        tracker
            .custom_kv
            .insert(hit.row_id(), hit.reset_ms.to_string());
    } else if is_generic_rate_limit(v) {
        let meta = tracker.session_meta.entry(session_id.to_owned()).or_default();
        meta.rate_limited = true;
        *status = SessionStatus::Error;
        *activity = format!("{} 触发 429 限流/配额耗尽", agent.label());
    }
}

fn apply_ranked_title(tracker: &mut TrackerState, session_id: &str, rank: u8, title: String) {
    let rank_key = format!("wb_title_rank:{session_id}");
    let current_rank = tracker
        .custom_kv
        .get(&rank_key)
        .and_then(|s| s.parse::<u8>().ok())
        .unwrap_or(u8::MAX);
    if rank <= current_rank {
        tracker.custom_kv.insert(rank_key, rank.to_string());
        let meta = tracker.session_meta.entry(session_id.to_owned()).or_default();
        meta.title = Some(title);
    }
}

fn parse_timestamp_ms(v: &Value) -> Option<i64> {
    if let Some(s) = non_empty(v) {
        return parse_rfc3339_ms(s).or_else(|| s.parse::<i64>().ok());
    }
    v.as_i64().filter(|n| *n > 0).or_else(|| {
        v.as_f64()
            .filter(|f| f.is_finite() && *f > 0.0)
            .map(|f| f as i64)
    })
}
