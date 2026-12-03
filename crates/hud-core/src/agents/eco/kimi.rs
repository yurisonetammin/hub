//! Kimi Code (`~/.kimi-code/sessions`, `~/.kimi/sessions`) JSONL scanner & quota reader.
use crate::agents::common::{
    file_mtime_ms, is_recently_modified, make_event_key, parse_rfc3339_ms, project_from_cwd,
    read_jsonl_incremental,
};
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext, ScanOutput, SessionDelta,
    TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use reqwest::blocking::Client;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const KIMI_CODE_USAGE_URL: &str = "https://api.kimi.com/coding/v1/usages";
const MOONSHOT_BALANCE_URL: &str = "https://api.moonshot.cn/v1/users/me/balance";

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for sessions_root in kimi_session_roots(ctx) {
        walk_sessions(&sessions_root, 0, tracker, &mut out);
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let Some((key, is_kimi_code)) = read_kimi_credential(ctx) else {
        return Vec::new();
    };
    let Some(client) = Client::builder().timeout(Duration::from_secs(6)).build().ok() else {
        return Vec::new();
    };
    if is_kimi_code {
        if let Ok(resp) = client.get(KIMI_CODE_USAGE_URL).bearer_auth(&key).send() {
            if matches!(resp.status().as_u16(), 401 | 403) {
                return vec![auth_required_view(ctx.now_ms)];
            }
            if let Ok(body) = resp.json::<Value>() {
                if let Some(view) = parse_kimi_usage(&body, ctx.now_ms) {
                    return vec![view];
                }
            }
        }
    }
    if let Ok(resp) = client.get(MOONSHOT_BALANCE_URL).bearer_auth(&key).send() {
        if matches!(resp.status().as_u16(), 401 | 403) {
            return vec![auth_required_view(ctx.now_ms)];
        }
        if let Ok(body) = resp.json::<Value>() {
            if let Some(view) = parse_moonshot_balance(&body, ctx.now_ms) {
                return vec![view];
            }
        }
    }
    Vec::new()
}

fn kimi_session_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(env) = std::env::var_os("KIMI_CODE_HOME").filter(|v| !v.is_empty()) {
        roots.push(PathBuf::from(env).join("sessions"));
    }
    for home in &ctx.homes {
        for sub in [".kimi-code/sessions", ".kimi/sessions"] {
            let p = home.join(sub);
            if !roots.contains(&p) { roots.push(p); }
        }
    }
    roots
}

fn walk_sessions(dir: &Path, depth: usize, tracker: &mut TrackerState, out: &mut ScanOutput) {
    if depth > 5 { return; }
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            walk_sessions(&p, depth + 1, tracker, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("jsonl")
            && is_recently_modified(&p, 30 * 60)
        {
            scan_kimi_file(&p, tracker, out);
        }
    }
}

pub(crate) fn scan_kimi_file(path: &Path, tracker: &mut TrackerState, out: &mut ScanOutput) {
    let lines = read_jsonl_incremental(path, tracker);
    if lines.is_empty() { return; }

    let dir = path.parent().unwrap_or_else(|| Path::new(""));
    let modern = dir.parent().and_then(Path::file_name).is_some_and(|n| n == "agents");
    let agent_name = if modern {
        dir.file_name().unwrap_or_default().to_string_lossy().into_owned()
    } else {
        "main".to_string()
    };
    let folder = if modern { dir.parent().and_then(Path::parent).unwrap_or(dir) } else { dir };
    let folder_name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let sid = format!("{folder_name}:{agent_name}");
    let parent_id = (modern && agent_name != "main").then(|| format!("{folder_name}:main"));

    let meta_key = format!("kimi:{sid}");
    let req_kv = format!("kimi:req:{sid}");
    let mut meta = tracker.session_meta.get(&meta_key).cloned().unwrap_or_default();
    meta.parent_session_id = meta.parent_session_id.or(parent_id);
    let mut req_at: Option<i64> = tracker.custom_kv.get(&req_kv).and_then(|s| s.parse().ok());

    let mut status = SessionStatus::Running;
    let mut activity = "Kimi 会话活动中".to_string();
    let mut last_ts = file_mtime_ms(path);
    let mut touched = false;

    for (line_no, raw) in lines {
        let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue };
        let kind = v["type"].as_str().unwrap_or("");
        if modern {
            if let Some(at) = parse_kimi_time(&v["time"]) { last_ts = last_ts.max(at); }
            match kind {
                "profile.bind" => {
                    if let Some(cwd) = v["environmentDisclosure"]["cwd"].as_str().filter(|s| !s.is_empty()) {
                        meta.cwd = Some(cwd.to_owned());
                    }
                    touched = true;
                }
                "turn.prompt" => {
                    touched = true;
                    status = SessionStatus::Running;
                    activity = "Kimi 处理用户输入".to_string();
                    if meta.title.is_none() && agent_name == "main" {
                        let prompt = v["input"]
                            .as_array()
                            .and_then(|a| a.iter().find_map(|i| i["text"].as_str()))
                            .or_else(|| v["input"].as_str());
                        if let Some(p) = prompt.map(str::trim).filter(|s| !s.is_empty()) {
                            meta.title = Some(p.chars().take(72).collect());
                        }
                    }
                }
                "llm.request" => {
                    if let Some(m) = v["model"].as_str().filter(|s| !s.is_empty() && !s.starts_with("__")) {
                        meta.model = Some(m.to_owned());
                    }
                    req_at = parse_kimi_time(&v["time"]);
                }
                "turn.ended" => {
                    touched = true;
                    status = if !v["error"].is_null() {
                        activity = "Kimi 回合失败".into();
                        SessionStatus::Error
                    } else if v["reason"] == "cancelled" {
                        activity = "Kimi 回合已取消".into();
                        SessionStatus::Idle
                    } else {
                        activity = "Kimi 回合已完成".into();
                        SessionStatus::Done
                    };
                }
                "usage.record" if v["usageScope"] == "turn" => {
                    touched = true;
                    let u = &v["usage"];
                    let inp = u["inputOther"].as_u64().unwrap_or(0);
                    let out_t = u["output"].as_u64().unwrap_or(0);
                    let read = u["inputCacheRead"].as_u64().unwrap_or(0);
                    let write = u["inputCacheCreation"].as_u64().unwrap_or(0);
                    if inp + out_t + read + write > 0 {
                        let at = parse_kimi_time(&v["time"]).unwrap_or(last_ts);
                        let dur = req_at.take().and_then(|r| u64::try_from(at - r).ok()).filter(|&d| d > 0 && d <= 3_600_000);
                        meta.last_duration_ms = dur.or(meta.last_duration_ms);
                        let model = v["model"]
                            .as_str()
                            .filter(|s| !s.is_empty() && !s.starts_with("__"))
                            .map(str::to_owned)
                            .or_else(|| meta.model.clone())
                            .unwrap_or_else(|| "kimi-k2".into());
                        let event_key = make_event_key(AgentKind::Kimi, &sid, None, &sid, line_no);
                        out.usages.push(UsageDelta { tools: Vec::new(),
                            event_key, timestamp_ms: at, agent: AgentKind::Kimi,
                            session_id: sid.clone(),
                            project: project_from_cwd(AgentKind::Kimi, meta.cwd.as_deref()),
                            model, input_tokens: inp, output_tokens: out_t, reasoning_tokens: 0,
                            cache_read_tokens: read, cache_write_tokens: write,
                            model_provider: Some("moonshot".into()), is_local_free: false,
                            duration_ms: dur, context_window: None, compacted: false,
                        });
                    }
                }
                _ => {}
            }
        } else if v["message"]["type"] == "StatusUpdate" && v["message"]["payload"]["token_usage"].is_object() {
            touched = true;
            let p = &v["message"]["payload"];
            let u = &p["token_usage"];
            let at = v["timestamp"].as_f64().filter(|&n| n > 0.0).map(|n| (n * 1000.0) as i64).unwrap_or(last_ts);
            last_ts = last_ts.max(at);
            let inp = u["input_other"].as_u64().unwrap_or(0);
            let out_t = u["output"].as_u64().unwrap_or(0);
            let read = u["input_cache_read"].as_u64().unwrap_or(0);
            let write = u["input_cache_creation"].as_u64().unwrap_or(0);
            if inp + out_t + read + write > 0 {
                let stable = p["message_id"].as_str();
                let event_key = make_event_key(AgentKind::Kimi, &sid, stable, &sid, line_no);
                out.usages.push(UsageDelta { tools: Vec::new(),
                    event_key, timestamp_ms: at, agent: AgentKind::Kimi, session_id: sid.clone(),
                    project: project_from_cwd(AgentKind::Kimi, meta.cwd.as_deref()),
                    model: meta.model.clone().unwrap_or_else(|| "kimi-k2".into()),
                    input_tokens: inp, output_tokens: out_t, reasoning_tokens: 0,
                    cache_read_tokens: read, cache_write_tokens: write,
                    model_provider: Some("moonshot".into()), is_local_free: false,
                    duration_ms: None, context_window: None, compacted: false,
                });
            }
        }
    }

    if let Some(r) = req_at { tracker.custom_kv.insert(req_kv, r.to_string()); }
    tracker.session_meta.insert(meta_key, meta.clone());
    if touched {
        let mut delta = SessionDelta::new(AgentKind::Kimi, sid, status, activity, last_ts);
        delta.cwd = meta.cwd;
        delta.title_hint = meta.title;
        delta.model = meta.model;
        delta.parent_session_id = meta.parent_session_id;
        delta.last_duration_ms = meta.last_duration_ms;
        out.sessions.push(delta);
    }
}

fn parse_kimi_time(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str().and_then(parse_rfc3339_ms))
}

fn read_kimi_credential(ctx: &ScanContext) -> Option<(String, bool)> {
    if let Ok(k) = std::env::var("KIMI_CODE_API_KEY") {
        if !k.trim().is_empty() { return Some((k.trim().to_owned(), true)); }
    }
    for home in &ctx.homes {
        let path = home.join(".kimi-code/credentials/kimi-code.json");
        if let Ok(bytes) = fs::read(&path) {
            if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
                if let Some(t) = val["access_token"].as_str().or_else(|| val["api_key"].as_str()) {
                    if !t.trim().is_empty() { return Some((t.trim().to_owned(), true)); }
                }
            }
        }
    }
    let key = std::env::var("KIMI_API_KEY").ok()?;
    (!key.trim().is_empty()).then(|| (key.trim().to_owned(), false))
}

fn auth_required_view(now_ms: i64) -> AccountQuotaView {
    AccountQuotaView {
        id: "kimi:api".into(), agent: AgentKind::Kimi, provider: "Kimi".into(),
        account_label: Some("Kimi".into()), plan: None, status: QuotaStatus::AuthRequired,
        windows: Vec::new(), balance: None, balance_currency: None,
        note: Some("Kimi credentials rejected (401/403).".into()), updated_at_ms: now_ms, reset_credits: None,
    }
}

pub(crate) fn parse_kimi_usage(body: &Value, now_ms: i64) -> Option<AccountQuotaView> {
    let mut windows = Vec::new();
    for item in body["limits"].as_array().into_iter().flatten() {
        let detail = item.get("detail").filter(|d| d.is_object()).unwrap_or(item);
        let limit = detail["limit"].as_f64().filter(|&n| n > 0.0)?;
        let used = detail["used"].as_f64().unwrap_or(0.0);
        let pct = (used / limit * 100.0).clamp(0.0, 100.0);
        let label = item["window"]["duration"]
            .as_u64()
            .map(|d| if d <= 300 { "5h".into() } else { "Weekly".into() })
            .unwrap_or_else(|| "Quota".into());
        windows.push(QuotaWindow {
            label, used_pct: Some(pct), remaining_pct: Some((100.0 - pct).clamp(0.0, 100.0)),
            used: Some(used), limit: Some(limit), unit: None,
            resets_at_ms: detail["resetTime"].as_str().and_then(parse_rfc3339_ms),
        });
    }
    if windows.is_empty() { return None; }
    Some(AccountQuotaView {
        id: "kimi:code".into(), agent: AgentKind::Kimi, provider: "Kimi Code".into(),
        account_label: Some("Kimi Code".into()), plan: body["plan"].as_str().map(str::to_owned),
        status: QuotaStatus::Ok, windows, balance: None, balance_currency: None,
        note: None, updated_at_ms: now_ms, reset_credits: None,
    })
}

pub(crate) fn parse_moonshot_balance(body: &Value, now_ms: i64) -> Option<AccountQuotaView> {
    let bal = body["data"]["available_balance"].as_f64()?;
    Some(AccountQuotaView {
        id: "kimi:moonshot".into(), agent: AgentKind::Kimi, provider: "Moonshot".into(),
        account_label: Some("Moonshot API".into()), plan: Some("Pay-as-you-go".into()),
        status: if bal > 0.0 { QuotaStatus::Ok } else { QuotaStatus::RateLimited },
        windows: Vec::new(), balance: Some(bal), balance_currency: Some("CNY".into()),
        note: None, updated_at_ms: now_ms, reset_credits: None,
    })
}
