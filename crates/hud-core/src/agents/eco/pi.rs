use crate::agents::common::{
    file_mtime_ms, is_local_provider_url, is_recently_modified, make_event_key, parse_rfc3339_ms,
    project_from_cwd, read_jsonl_incremental,
};
use crate::agents::types::{
    AccountQuotaView, ScanContext, ScanOutput, SessionDelta, TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const COPIED_HISTORY_GRACE_MS: i64 = 1_000;

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for (agent, root) in session_roots(ctx) {
        if root.is_dir() {
            scan_root(agent, &root, tracker, &mut out);
        }
    }
    out
}

pub fn poll_accounts(_ctx: &ScanContext) -> Vec<AccountQuotaView> {
    Vec::new()
}

fn session_roots(ctx: &ScanContext) -> Vec<(AgentKind, PathBuf)> {
    let mut roots = Vec::new();
    if let Ok(pi_dir) = std::env::var("PI_CODING_AGENT_DIR") {
        let p = PathBuf::from(pi_dir).join("sessions");
        if p.is_dir() {
            roots.push((AgentKind::Pi, p));
        }
    }
    for home in &ctx.homes {
        let pi = home.join(".pi").join("agent").join("sessions");
        if pi.is_dir() && !roots.iter().any(|(_, r)| r == &pi) {
            roots.push((AgentKind::Pi, pi));
        }
        let omp = home.join(".omp").join("agent").join("sessions");
        if omp.is_dir() && !roots.iter().any(|(_, r)| r == &omp) {
            roots.push((AgentKind::OhMyPi, omp));
        }
    }
    roots
}

pub(crate) fn scan_root(
    agent: AgentKind,
    root: &Path,
    tracker: &mut TrackerState,
    out: &mut ScanOutput,
) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                // Skip Oh My Pi GC staging directories (.omp-gc-compress-*)
                if agent == AgentKind::OhMyPi
                    && p.file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|n| n.starts_with('.'))
                {
                    continue;
                }
                stack.push(p);
                continue;
            }
            if p.extension().and_then(|e| e.to_str()) != Some("jsonl")
                || !is_recently_modified(&p, 24 * 3600)
            {
                continue;
            }
            scan_jsonl_file(agent, &p, tracker, out);
        }
    }
}

pub(crate) fn scan_jsonl_file(
    agent: AgentKind,
    path: &Path,
    tracker: &mut TrackerState,
    out: &mut ScanOutput,
) {
    let lines = read_jsonl_incremental(path, tracker);
    if lines.is_empty() {
        return;
    }
    let mtime_ms = file_mtime_ms(path);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("pi-session")
        .to_string();
    let prefix = agent.cli_arg();
    let session_key_kv = format!("{prefix}:sid:{}", path.display());
    let copied_before_kv = format!("{prefix}:copied_before:{}", path.display());

    let mut session_id = tracker
        .custom_kv
        .get(&session_key_kv)
        .cloned()
        .unwrap_or_else(|| format!("{prefix}:{stem}"));
    let mut copied_before: Option<i64> = tracker
        .custom_kv
        .get(&copied_before_kv)
        .and_then(|s| s.parse::<i64>().ok());

    let meta = tracker.session_meta.entry(session_id.clone()).or_default();
    let mut cwd = meta.cwd.clone();
    let mut title = meta.title.clone();
    let mut model = meta.model.clone().unwrap_or_else(|| "claude-sonnet-4".into());
    let mut parent = meta.parent_session_id.clone();
    let mut last_ts = mtime_ms;
    let mut activity = format!("{} 会话活动", agent.label());

    for (line_no, line) in lines {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let kind = v["type"].as_str().unwrap_or("");
        let ts_ms = parse_ts(&v["timestamp"]);

        match kind {
            "session" => {
                if let Some(id) = str_nonempty(&v["id"]) {
                    session_id = format!("{prefix}:{id}");
                    tracker.custom_kv.insert(session_key_kv.clone(), session_id.clone());
                }
                if let Some(c) = str_nonempty(&v["cwd"]) {
                    cwd = Some(c.to_owned());
                }
                if let Some(t) = str_nonempty(&v["title"]) {
                    title = Some(t.to_owned());
                }
                if let Some(p) = str_nonempty(&v["parentSession"]) {
                    parent = Some(format!("{prefix}:{p}"));
                    if agent == AgentKind::OhMyPi {
                        if let Some(at) = ts_ms {
                            let cutoff = at - COPIED_HISTORY_GRACE_MS;
                            copied_before = Some(cutoff);
                            tracker.custom_kv.insert(copied_before_kv.clone(), cutoff.to_string());
                        }
                    }
                }
                if let Some(at) = ts_ms {
                    last_ts = last_ts.max(at);
                }
            }
            "session_info" => {
                title = str_nonempty(&v["name"]).map(str::to_owned);
            }
            "title_change" => {
                if let Some(t) = str_nonempty(&v["title"]) {
                    title = Some(t.to_owned());
                }
            }
            "model_change" => {
                let next_model = str_nonempty(&v["modelId"]).or_else(|| {
                    let is_default = str_nonempty(&v["role"]).is_none_or(|r| r == "default");
                    is_default
                        .then(|| str_nonempty(&v["model"]))
                        .flatten()
                        .map(|m| m.split_once('/').map_or(m, |(_, id)| id))
                });
                if let Some(m) = next_model {
                    model = m.to_owned();
                }
            }
            "message" => {
                let msg = &v["message"];
                let role = msg["role"].as_str().unwrap_or("");
                if role == "user" && title.is_none() {
                    if let Some(prompt) = extract_text_content(&msg["content"]) {
                        title = Some(prompt.chars().take(60).collect());
                    }
                } else if role == "assistant" {
                    let at = ts_ms.or_else(|| parse_ts(&msg["timestamp"])).unwrap_or(mtime_ms);
                    last_ts = last_ts.max(at);
                    if copied_before.is_none_or(|cut| at >= cut) {
                        if let Some(u) = emit_usage(agent, &session_id, &stem, line_no, &v, msg, at, cwd.as_deref(), &model) {
                            model = u.model.clone();
                            activity = format!("{} 生成响应 ({})", agent.label(), u.model);
                            out.usages.push(u);
                        }
                    }
                }
            }
            "model_usage" => {
                let at = ts_ms.unwrap_or(mtime_ms);
                last_ts = last_ts.max(at);
                if copied_before.is_none_or(|cut| at >= cut) {
                    if let Some(u) = emit_usage(agent, &session_id, &stem, line_no, &v, &v, at, cwd.as_deref(), &model) {
                        out.usages.push(u);
                    }
                }
            }
            _ => {}
        }
    }

    let meta_entry = tracker.session_meta.entry(session_id.clone()).or_default();
    meta_entry.cwd = cwd.clone();
    meta_entry.title = title.clone();
    meta_entry.model = Some(model.clone());
    meta_entry.parent_session_id = parent.clone();

    let mut delta = SessionDelta::new(agent, session_id, SessionStatus::Running, activity, last_ts);
    delta.cwd = cwd;
    delta.title_hint = title;
    delta.parent_session_id = parent;
    delta.model = Some(model);
    out.sessions.push(delta);
}

fn emit_usage(
    agent: AgentKind,
    session_id: &str,
    stem: &str,
    line_no: u64,
    entry: &Value,
    call: &Value,
    at: i64,
    cwd: Option<&str>,
    fallback_model: &str,
) -> Option<UsageDelta> {
    let u = call.get("usage").filter(|v| v.is_object())?;
    let input = u["input"].as_u64().unwrap_or(0);
    let output = u["output"].as_u64().unwrap_or(0);
    let cache_read = u["cacheRead"].as_u64().unwrap_or(0);
    let cache_write = u["cacheWrite"].as_u64().unwrap_or(0);
    if input == 0 && output == 0 && cache_read == 0 && cache_write == 0 {
        return None;
    }
    let model = str_nonempty(&call["model"]).unwrap_or(fallback_model).to_owned();
    let provider = str_nonempty(&call["provider"]).map(str::to_owned);
    let is_local = provider.as_deref().is_some_and(is_local_provider_url);
    let stable = str_nonempty(&call["responseId"])
        .map(|r| format!("resp:{r}"))
        .or_else(|| str_nonempty(&entry["id"]).map(|id| format!("entry:{id}")));
    Some(UsageDelta { tools: Vec::new(),
        event_key: make_event_key(agent, session_id, stable.as_deref(), stem, line_no),
        timestamp_ms: at,
        agent,
        session_id: session_id.to_owned(),
        project: project_from_cwd(agent, cwd),
        model,
        input_tokens: input,
        output_tokens: output,
        reasoning_tokens: 0,
        cache_read_tokens: cache_read,
        cache_write_tokens: cache_write,
        model_provider: provider,
        is_local_free: is_local,
        duration_ms: None,
        context_window: None,
        compacted: false,
    })
}

fn parse_ts(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_f64().map(|n| n as i64))
        .or_else(|| v.as_str().and_then(parse_rfc3339_ms))
}

fn str_nonempty(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn extract_text_content(content: &Value) -> Option<String> {
    if let Some(s) = str_nonempty(content) {
        return Some(s.to_owned());
    }
    content.as_array()?.iter().find_map(|part| {
        (part["type"] == "text")
            .then(|| str_nonempty(&part["text"]))
            .flatten()
            .map(str::to_owned)
    })
}
