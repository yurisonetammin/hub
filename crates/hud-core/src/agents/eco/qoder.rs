//! Qoder, Qoder CN, and QoderWork JSONL transcript scanner & credit quota reader.
use crate::agents::common::{
    file_mtime_ms, is_recently_modified, make_event_key, parse_rfc3339_ms, project_from_cwd,
    read_jsonl_incremental,
};
use crate::agents::types::{
    AccountQuotaView, ScanContext, ScanOutput, SessionDelta, TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) struct QoderSpec {
    pub agent: AgentKind,
    pub id: &'static str,
    pub label: &'static str,
    pub provider: &'static str,
    pub china: bool,
    pub web_host: Option<&'static str>,
    pub env_var: Option<&'static str>,
    pub home_dir: &'static str,
    pub dat_dir: &'static str,
    pub dat_apps: &'static [&'static str],
    pub vscdb_dirs: &'static [&'static str],
    pub vscdb_apps: &'static [&'static str],
    pub openapi: &'static str,
}

pub(crate) const SPECS: [QoderSpec; 3] = [
    QoderSpec {
        agent: AgentKind::Qoder, id: "qoder", label: "Qoder", provider: "qoder", china: false,
        web_host: Some("qoder.com"),
        env_var: Some("QODER_CONFIG_DIR"), home_dir: ".qoder",
        dat_dir: "com.qoder.app.stable", dat_apps: &["Qoder App", "Qoder"],
        vscdb_dirs: &["Qoder"], vscdb_apps: &["Qoder", "Qoder App"],
        openapi: "https://openapi.qoder.sh",
    },
    QoderSpec {
        agent: AgentKind::QoderCn, id: "qoder_cn", label: "Qoder CN", provider: "qoder-cn", china: true,
        web_host: Some("qoder.com.cn"),
        env_var: Some("QODERCN_CONFIG_DIR"), home_dir: ".qoder-cn",
        dat_dir: "com.qoder.cn.stable", dat_apps: &["Qoder CN", "QoderCN", "Qoder App"],
        vscdb_dirs: &["QoderCN", "Qoder CN"], vscdb_apps: &["QoderCN", "Qoder CN", "Qoder"],
        openapi: "https://openapi.qoder.com.cn",
    },
    QoderSpec {
        agent: AgentKind::QoderWork, id: "qoder_work", label: "QoderWork", provider: "qoder-work", china: false,
        web_host: Some("qoder.com"),
        env_var: None, home_dir: ".qoderwork",
        dat_dir: "com.qoder.work.stable", dat_apps: &["QoderWork", "Qoder Work"],
        vscdb_dirs: &["QoderWork"], vscdb_apps: &["QoderWork", "Qoder"],
        openapi: "https://openapi.qoder.sh",
    },
];

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for spec in &SPECS {
        for projects_dir in project_roots(ctx, spec) {
            scan_projects_dir(&projects_dir, spec, tracker, &mut out);
        }
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    super::qoder_auth::poll_accounts(ctx)
}

fn project_roots(ctx: &ScanContext, spec: &QoderSpec) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(env_k) = spec.env_var {
        if let Some(v) = std::env::var_os(env_k).filter(|v| !v.is_empty()) {
            roots.push(PathBuf::from(v).join("projects"));
        }
    }
    for home in &ctx.homes {
        let p = home.join(spec.home_dir).join("projects");
        if !roots.contains(&p) { roots.push(p); }
    }
    if spec.agent == AgentKind::Qoder {
        if let Some(ref appdata) = ctx.appdata {
            roots.push(appdata.join("Qoder/SharedClientCache/cli/projects"));
        }
    }
    roots
}

fn scan_projects_dir(dir: &Path, spec: &QoderSpec, tracker: &mut TrackerState, out: &mut ScanOutput) {
    let Ok(projects) = fs::read_dir(dir) else { return };
    for proj in projects.flatten() {
        let proj_path = proj.path();
        if !proj_path.is_dir() { continue; }
        let Ok(entries) = fs::read_dir(&proj_path) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("jsonl")
                && is_recently_modified(&p, 30 * 60)
            {
                scan_transcript_file(&p, None, spec, tracker, out);
            } else if p.is_dir() {
                let sub_dir = p.join("subagents");
                let parent_id = p.file_name().and_then(|s| s.to_str()).map(str::to_owned);
                if let Ok(subs) = fs::read_dir(&sub_dir) {
                    for sub in subs.flatten() {
                        let sp = sub.path();
                        if sp.extension().and_then(|e| e.to_str()) == Some("jsonl")
                            && is_recently_modified(&sp, 30 * 60)
                        {
                            scan_transcript_file(&sp, parent_id.as_deref(), spec, tracker, out);
                        }
                    }
                }
            }
        }
    }
}

pub(crate) fn scan_transcript_file(
    path: &Path,
    parent_from_dir: Option<&str>,
    spec: &QoderSpec,
    tracker: &mut TrackerState,
    out: &mut ScanOutput,
) {
    let lines = read_jsonl_incremental(path, tracker);
    if lines.is_empty() { return; }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("qoder").to_string();
    let meta_key = format!("{}:{stem}", spec.id);
    let mut meta = tracker.session_meta.get(&meta_key).cloned().unwrap_or_default();
    if meta.parent_session_id.is_none() {
        meta.parent_session_id = parent_from_dir.map(str::to_owned);
    }

    let mut status = SessionStatus::Running;
    let mut activity = format!("{} 会话活动中", spec.label);
    let mut last_ts = file_mtime_ms(path);
    let mut touched = false;

    for (line_no, raw) in lines {
        let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue };
        // Skip forked lines copied from a different sessionId.
        if let Some(sid) = v["sessionId"].as_str() {
            if !sid.is_empty() && sid != stem && parent_from_dir.is_none() { continue; }
        }
        if let Some(ts) = v["timestamp"].as_str().and_then(parse_rfc3339_ms) {
            last_ts = last_ts.max(ts);
        }
        if let Some(c) = v["cwd"].as_str().filter(|s| !s.is_empty()) {
            meta.cwd = Some(c.to_owned());
        }
        match v["type"].as_str().unwrap_or("") {
            "user" => {
                touched = true;
                if meta.title.is_none() {
                    if let Some(prompt) = extract_typed_words(&v) {
                        meta.title = Some(prompt.chars().take(72).collect());
                    }
                }
                status = SessionStatus::Running;
            }
            "assistant" => {
                touched = true;
                let msg = &v["message"];
                if let Some(m) = msg["model"].as_str().filter(|s| !s.is_empty()) {
                    meta.model = Some(m.to_owned());
                }
                if msg["stop_reason"] == "end_turn" {
                    status = SessionStatus::Done;
                    activity = format!("{} 回合已完成", spec.label);
                } else {
                    status = SessionStatus::Running;
                    activity = format!("{} 正在生成响应", spec.label);
                }
                if let Some(usage) = msg.get("usage").filter(|u| u.is_object()) {
                    let raw_in = usage["input_tokens"].as_u64().unwrap_or(0);
                    let cache_r = usage["cache_read_input_tokens"].as_u64().unwrap_or(0);
                    let cache_w = usage["cache_creation_input_tokens"].as_u64().unwrap_or(0);
                    let out_t = usage["output_tokens"].as_u64().unwrap_or(0);
                    // Qoder reports OpenAI-style inclusive input_tokens; subtract cache_read when <= input.
                    let net_in = if cache_r <= raw_in { raw_in - cache_r } else { raw_in };
                    if raw_in + out_t + cache_r + cache_w > 0 {
                        let stable = msg["id"].as_str().or_else(|| v["uuid"].as_str());
                        let event_key = make_event_key(spec.agent, &stem, stable, &stem, line_no);
                        out.usages.push(UsageDelta { tools: Vec::new(),
                            event_key, timestamp_ms: last_ts, agent: spec.agent,
                            session_id: stem.clone(),
                            project: project_from_cwd(spec.agent, meta.cwd.as_deref()),
                            model: meta.model.clone().unwrap_or_else(|| "qwen3-coder".into()),
                            input_tokens: net_in, output_tokens: out_t, reasoning_tokens: 0,
                            cache_read_tokens: cache_r, cache_write_tokens: cache_w,
                            model_provider: Some("alibaba".into()), is_local_free: false,
                            duration_ms: None, context_window: None, compacted: false,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    tracker.session_meta.insert(meta_key, meta.clone());
    if touched {
        let mut delta = SessionDelta::new(spec.agent, stem, status, activity, last_ts);
        delta.cwd = meta.cwd;
        delta.title_hint = meta.title;
        delta.model = meta.model;
        delta.parent_session_id = meta.parent_session_id;
        out.sessions.push(delta);
    }
}

fn extract_typed_words(v: &Value) -> Option<&str> {
    if let Some(t) = v["humanInput"]["text"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(t);
    }
    if v["origin"].is_object() && v["origin"]["kind"] != "human" {
        return None;
    }
    v["message"]["content"].as_str().map(str::trim).filter(|s| !s.is_empty())
}
