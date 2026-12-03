//! Qwen Code (`~/.qwen/projects/**/*.jsonl`) JSONL scanner & credential status reader.
use crate::agents::common::{
    file_mtime_ms, is_recently_modified, make_event_key, parse_rfc3339_ms, project_from_cwd,
    read_jsonl_incremental,
};
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, ScanContext, ScanOutput, SessionDelta, TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for root in qwen_project_roots(ctx) {
        walk_qwen_dir(&root, 0, tracker, &mut out);
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    for home in qwen_home_dirs(ctx) {
        let oauth_path = home.join("oauth_creds.json");
        if let Ok(bytes) = fs::read(&oauth_path) {
            if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
                if let Some(view) = parse_qwen_oauth(&val, ctx.now_ms) {
                    return vec![view];
                }
            }
        }
    }
    Vec::new()
}

fn qwen_home_dirs(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for env_k in ["QWEN_RUNTIME_DIR", "QWEN_HOME"] {
        if let Some(v) = std::env::var_os(env_k).filter(|v| !v.is_empty()) {
            let p = PathBuf::from(v);
            if !dirs.contains(&p) { dirs.push(p); }
        }
    }
    for home in &ctx.homes {
        let p = home.join(".qwen");
        if !dirs.contains(&p) { dirs.push(p); }
    }
    dirs
}

fn qwen_project_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    qwen_home_dirs(ctx).into_iter().map(|d| d.join("projects")).collect()
}

fn walk_qwen_dir(dir: &Path, depth: usize, tracker: &mut TrackerState, out: &mut ScanOutput) {
    if depth > 4 { return; }
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if p.file_name().and_then(|n| n.to_str()) == Some("archive") { continue; }
            walk_qwen_dir(&p, depth + 1, tracker, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("jsonl")
            && is_recently_modified(&p, 30 * 60)
        {
            scan_qwen_file(&p, tracker, out);
        }
    }
}

pub(crate) fn scan_qwen_file(path: &Path, tracker: &mut TrackerState, out: &mut ScanOutput) {
    let lines = read_jsonl_incremental(path, tracker);
    if lines.is_empty() { return; }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("qwen").to_string();
    let file_key = path.to_string_lossy().into_owned();
    let sid_kv = format!("qwen:sid:{file_key}");
    let mut sid = tracker.custom_kv.get(&sid_kv).cloned().unwrap_or_else(|| stem.clone());

    let meta_key = format!("qwen:{sid}");
    let mut meta = tracker.session_meta.get(&meta_key).cloned().unwrap_or_default();
    let mut status = SessionStatus::Running;
    let mut activity = "Qwen Code 会话活动中".to_string();
    let mut last_ts = file_mtime_ms(path);
    let mut touched = false;

    for (line_no, raw) in lines {
        let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue };
        if let Some(id) = v["sessionId"].as_str().filter(|s| !s.is_empty()) {
            sid = id.to_owned();
            tracker.custom_kv.insert(sid_kv.clone(), sid.clone());
        }
        if meta.cwd.is_none() {
            if let Some(c) = v["cwd"].as_str().filter(|s| !s.is_empty()) {
                meta.cwd = Some(c.to_owned());
            }
        }
        if let Some(ts) = v["timestamp"].as_str().and_then(parse_rfc3339_ms) {
            last_ts = last_ts.max(ts);
        }

        if v["type"] == "system" && v["subtype"] == "custom_title" {
            if let Some(title) = v["systemPayload"]["customTitle"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                meta.title = Some(title.to_owned());
                touched = true;
            }
            continue;
        }

        if v["type"] == "user" && v["subtype"].is_null() {
            touched = true;
            status = SessionStatus::Running;
            if meta.title.is_none() {
                if let Some(prompt) = extract_parts_text(&v["message"]["parts"]) {
                    meta.title = Some(prompt.chars().take(72).collect());
                }
            }
            continue;
        }

        if v["type"] == "assistant" {
            touched = true;
            status = SessionStatus::Done;
            activity = "Qwen Code 回合已完成".to_string();
            continue;
        }

        if !v["forkedFrom"].is_null() || v["type"] != "system" || v["subtype"] != "ui_telemetry" {
            continue;
        }
        let e = &v["systemPayload"]["uiEvent"];
        if e["event.name"] != "qwen-code.api_response" {
            continue;
        }
        touched = true;
        let at_ms = e["event.timestamp"]
            .as_str()
            .and_then(parse_rfc3339_ms)
            .unwrap_or(last_ts);
        last_ts = last_ts.max(at_ms);

        let inp = e["input_token_count"].as_u64().unwrap_or(0);
        let read = e["cached_content_token_count"].as_u64().unwrap_or(0);
        if read > inp { continue; }
        let raw_out = e["output_token_count"].as_u64().unwrap_or(0);
        let thought = e["thoughts_token_count"].as_u64().unwrap_or(0);
        let total = e["total_token_count"].as_u64().unwrap_or(0);
        let separate = thought > 0 && total == inp.saturating_add(raw_out).saturating_add(thought);
        let (out_tok, reason_tok) = if separate {
            (raw_out, thought)
        } else {
            let r = thought.min(raw_out);
            (raw_out - r, r)
        };
        let model = e["model"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("qwen3-coder")
            .to_owned();
        meta.model = Some(model.clone());
        activity = format!("Qwen Code 调用 {model}");

        if inp + raw_out + thought > 0 {
            let stable = v["uuid"].as_str();
            let event_key = make_event_key(AgentKind::Qwen, &sid, stable, &stem, line_no);
            out.usages.push(UsageDelta { tools: Vec::new(),
                event_key, timestamp_ms: at_ms, agent: AgentKind::Qwen,
                session_id: sid.clone(),
                project: project_from_cwd(AgentKind::Qwen, meta.cwd.as_deref()),
                model, input_tokens: inp - read, output_tokens: out_tok,
                reasoning_tokens: reason_tok, cache_read_tokens: read, cache_write_tokens: 0,
                model_provider: Some("alibaba".into()), is_local_free: false,
                duration_ms: e["duration_ms"].as_u64(), context_window: None, compacted: false,
            });
        }
    }

    tracker.session_meta.insert(format!("qwen:{sid}"), meta.clone());
    if touched {
        let mut delta = SessionDelta::new(AgentKind::Qwen, sid, status, activity, last_ts);
        delta.cwd = meta.cwd;
        delta.title_hint = meta.title;
        delta.model = meta.model;
        out.sessions.push(delta);
    }
}

fn extract_parts_text(parts: &Value) -> Option<String> {
    let joined = parts
        .as_array()?
        .iter()
        .filter_map(|p| p["text"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!joined.is_empty()).then_some(joined)
}

pub(crate) fn parse_qwen_oauth(val: &Value, now_ms: i64) -> Option<AccountQuotaView> {
    let has_token = val["access_token"].as_str().is_some_and(|s| !s.trim().is_empty());
    if !has_token { return None; }
    let expired = val["expiry_date"]
        .as_i64()
        .is_some_and(|exp| exp > 0 && exp <= now_ms);
    let label = val["email"]
        .as_str()
        .or_else(|| val["resource_url"].as_str())
        .unwrap_or("Qwen OAuth")
        .to_owned();
    Some(AccountQuotaView {
        id: format!("qwen:{label}"),
        agent: AgentKind::Qwen,
        provider: "Qwen Code".into(),
        account_label: Some(label),
        plan: Some("Qwen OAuth".into()),
        status: if expired { QuotaStatus::AuthRequired } else { QuotaStatus::Ok },
        windows: Vec::new(),
        balance: None,
        balance_currency: None,
        note: Some(if expired {
            "Qwen OAuth token expired; sign in again via `qwen`.".into()
        } else {
            "Qwen Code OAuth authenticated (no public quota endpoint).".into()
        }),
        updated_at_ms: now_ms, reset_credits: None,
    })
}
