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

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for root in openclaw_roots(ctx) {
        if root.is_dir() {
            scan_agents_dir(&root, tracker, &mut out);
        }
    }
    out
}

pub fn poll_accounts(_ctx: &ScanContext) -> Vec<AccountQuotaView> {
    Vec::new()
}

fn openclaw_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(state_dir) = std::env::var("OPENCLAW_STATE_DIR") {
        let p = PathBuf::from(state_dir).join("agents");
        if p.is_dir() {
            roots.push(p);
        }
    }
    for home in &ctx.homes {
        for base in [".openclaw", ".clawdbot"] {
            let p = home.join(base).join("agents");
            if p.is_dir() {
                roots.push(p);
            }
        }
        // Beside profiles: ~/.openclaw-<profile>/agents
        if let Ok(entries) = fs::read_dir(home) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir()
                    && p.file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|n| n.starts_with(".openclaw-"))
                {
                    let agents_dir = p.join("agents");
                    if agents_dir.is_dir() {
                        roots.push(agents_dir);
                    }
                }
            }
        }
    }
    roots.sort();
    roots.dedup();
    roots
}

pub(crate) fn scan_agents_dir(root: &Path, tracker: &mut TrackerState, out: &mut ScanOutput) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !name.contains(".jsonl") || !is_recently_modified(&p, 24 * 3600) {
                continue;
            }
            scan_transcript_file(&p, tracker, out);
        }
    }
}

pub(crate) fn scan_transcript_file(
    path: &Path,
    tracker: &mut TrackerState,
    out: &mut ScanOutput,
) {
    let lines = read_jsonl_incremental(path, tracker);
    if lines.is_empty() {
        return;
    }
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("session.jsonl");
    let stem = file_name.split(".jsonl").next().unwrap_or("session");
    let archived = file_name != format!("{stem}.jsonl");
    let session_id = format!("openclaw:{stem}");
    let mtime_ms = file_mtime_ms(path);

    let agent_folder = path
        .parent()
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .map(|a| format!("OpenClaw · {a}"));

    let meta = tracker.session_meta.entry(session_id.clone()).or_default();
    let mut cwd = meta.cwd.clone();
    let mut title = meta.title.clone();
    let mut model = meta.model.clone().unwrap_or_else(|| "claude-sonnet-4".into());
    let mut last_ts = mtime_ms;
    let mut activity = "OpenClaw 会话活动".to_string();

    for (line_no, line) in lines {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        match v["type"].as_str().unwrap_or("") {
            "session" => {
                if let Some(c) = str_nonempty(&v["cwd"]) {
                    cwd = Some(c.to_owned());
                }
            }
            "model_change" => {
                if let Some(m) = str_nonempty(&v["modelId"]) {
                    model = m.to_owned();
                }
            }
            "message" => {
                let m = &v["message"];
                if m["role"] == "user" && title.is_none() {
                    let raw = m["content"].as_str().or_else(|| {
                        m["content"].as_array().and_then(|arr| {
                            arr.iter().find(|p| p["type"] == "text").and_then(|p| p["text"].as_str())
                        })
                    });
                    if let Some(cleaned) = raw.and_then(|s| crate::agents::title_clean::sanitize_title(s, 80)) {
                        title = Some(cleaned);
                    }
                    continue;
                }
                if m["role"] != "assistant" || !m["usage"].is_object() {
                    continue;
                }
                // Skip mirrored/injected/delegated transcripts (matching agenthub)
                if m["api"] == "openclaw-transcript"
                    || str_nonempty(&m["provider"])
                        .is_some_and(|p| p.eq_ignore_ascii_case("claude-cli"))
                    || (m["provider"] == "openclaw"
                        && matches!(
                            str_nonempty(&m["model"]),
                            Some("delivery-mirror" | "gateway-injected")
                        ))
                    || str_nonempty(&m["idempotencyKey"])
                        .is_some_and(|k| k.starts_with("codex-app-server:"))
                {
                    continue;
                }
                let at = parse_ts(&m["timestamp"])
                    .or_else(|| parse_ts(&v["timestamp"]))
                    .unwrap_or(mtime_ms);
                last_ts = last_ts.max(at);
                let u = &m["usage"];
                let input = u["input"].as_u64().unwrap_or(0);
                let output = u["output"].as_u64().unwrap_or(0);
                let cache_read = u["cacheRead"].as_u64().unwrap_or(0);
                let cache_write = u["cacheWrite"].as_u64().unwrap_or(0);
                if input == 0 && output == 0 && cache_read == 0 && cache_write == 0 {
                    continue;
                }
                let call_model = str_nonempty(&m["model"]).unwrap_or(&model).to_owned();
                let provider = str_nonempty(&m["provider"]).map(str::to_owned);
                let is_local = provider.as_deref().is_some_and(is_local_provider_url);
                model = call_model.clone();
                activity = format!("OpenClaw 响应 ({call_model})");

                let stable = str_nonempty(&m["responseId"])
                    .map(|r| format!("resp:{r}"))
                    .or_else(|| str_nonempty(&v["id"]).map(|id| format!("entry:{id}")));
                out.usages.push(UsageDelta { tools: Vec::new(),
                    event_key: make_event_key(
                        AgentKind::OpenClaw,
                        &session_id,
                        stable.as_deref(),
                        stem,
                        line_no,
                    ),
                    timestamp_ms: at,
                    agent: AgentKind::OpenClaw,
                    session_id: session_id.clone(),
                    project: project_from_cwd(AgentKind::OpenClaw, cwd.as_deref()),
                    model: call_model,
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
                });
            }
            _ => {}
        }
    }

    let meta_entry = tracker.session_meta.entry(session_id.clone()).or_default();
    meta_entry.cwd = cwd.clone();
    meta_entry.title = title.clone();
    meta_entry.model = Some(model.clone());

    let status = if archived {
        SessionStatus::Done
    } else {
        SessionStatus::Running
    };
    let mut delta = SessionDelta::new(AgentKind::OpenClaw, session_id, status, activity, last_ts);
    delta.cwd = cwd;
    delta.title_hint = title.or(agent_folder);
    delta.model = Some(model);
    out.sessions.push(delta);
}

fn parse_ts(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_f64().map(|n| n as i64))
        .or_else(|| v.as_str().and_then(parse_rfc3339_ms))
}

fn str_nonempty(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}
