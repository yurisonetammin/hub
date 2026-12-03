//! DeepSeek Harness (`~/.dsh/sessions/*.jsonl`) scanner and official balance reader.
mod accounts;

use crate::agents::common::{
    file_mtime_ms, is_local_provider_url, is_recently_modified, make_event_key, parse_rfc3339_ms,
    project_from_cwd, read_jsonl_incremental,
};
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, ScanContext, ScanOutput, SessionDelta, TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use reqwest::blocking::Client;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const BALANCE_URL: &str = "https://api.deepseek.com/user/balance";

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for root in dsh_roots(ctx) {
        let sessions_dir = root.join("sessions");
        let Ok(entries) = fs::read_dir(&sessions_dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("jsonl")
                && is_recently_modified(&path, 30 * 60)
            {
                scan_session_file(&path, tracker, ctx.now_ms, &mut out);
            }
        }
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let keys = accounts::routed_keys(ctx);
    if keys.is_empty() { return Vec::new(); }
    let Ok(client) = Client::builder().timeout(Duration::from_secs(6))
        .redirect(reqwest::redirect::Policy::none()).build()
    else { return Vec::new() };
    keys.into_iter().filter_map(|(key, agents)| {
        let mut balance = fetch_deepseek_balance(&client, &key, ctx.now_ms)?;
        let scope = format!("{:x}", Sha256::digest(key.as_bytes()));
        let clients: Vec<_> = agents.iter().map(AgentKind::label).collect();
        balance.id = format!("deepseek:api:{}", &scope[..24]);
        balance.account_label = Some(format!("DeepSeek API · {}", clients.join(" / ")));
        Some(balance)
    }).collect()
}

fn dsh_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(env) = std::env::var_os("DSH_HOME").filter(|v| !v.is_empty()) {
        roots.push(PathBuf::from(env));
    }
    for home in &ctx.homes {
        let p = home.join(".dsh");
        if !roots.contains(&p) {
            roots.push(p);
        }
    }
    roots
}

pub(crate) fn scan_session_file(
    path: &Path,
    tracker: &mut TrackerState,
    _now_ms: i64,
    out: &mut ScanOutput,
) {
    let lines = read_jsonl_incremental(path, tracker);
    if lines.is_empty() {
        return;
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("dsh").to_string();
    let file_key = path.to_string_lossy().into_owned();
    let sid_kv = format!("dsh:sid:{file_key}");
    let seed_kv = format!("dsh:seed:{file_key}");
    let req_kv = format!("dsh:req:{file_key}");

    let mut sid = tracker.custom_kv.get(&sid_kv).cloned().unwrap_or_else(|| stem.clone());
    let mut seed_len: u64 = tracker.custom_kv.get(&seed_kv).and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut req_at: Option<i64> = tracker.custom_kv.get(&req_kv).and_then(|s| s.parse().ok());

    let meta_key = format!("deepseek:{sid}");
    let mut meta = tracker.session_meta.get(&meta_key).cloned().unwrap_or_default();
    let mut status = SessionStatus::Running;
    let mut activity = "DeepSeek Harness 运行中".to_string();
    let mut last_ts = file_mtime_ms(path);
    let mut touched = false;

    for (line_no, raw) in lines {
        let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue };
        let kind = v["type"].as_str().unwrap_or("");
        let d = &v["data"];
        if kind == "session" {
            if let Some(id) = v["id"].as_str().filter(|s| !s.is_empty()) {
                sid = id.to_owned();
                tracker.custom_kv.insert(sid_kv.clone(), sid.clone());
            }
            if let Some(cwd) = v["cwd"].as_str().filter(|s| !s.is_empty()) {
                meta.cwd = Some(cwd.to_owned());
            }
            if v["origin"] == "subagent" || v["delegationDepth"].as_u64().unwrap_or(0) > 0 {
                meta.parent_session_id = v["parentId"]
                    .as_str()
                    .or_else(|| v["parentSessionId"].as_str())
                    .map(str::to_owned);
            }
            seed_len = v["seedLength"].as_u64().unwrap_or(0);
            tracker.custom_kv.insert(seed_kv.clone(), seed_len.to_string());
            touched = true;
            continue;
        }
        if kind == "request/header" || kind == "request/context" {
            let cfg = if kind == "request/header" { &d["header"]["config"] } else { d };
            if let Some(m) = cfg["model"].as_str().filter(|s| !s.is_empty()) {
                meta.model = Some(m.to_owned());
            }
            if let Some(p) = cfg["provider"].as_str().filter(|s| !s.is_empty()) {
                let norm = if p == "deepseek-account" { "deepseek-official" } else { p };
                meta.is_local_free = is_local_provider_url(norm);
                meta.model_provider = Some(norm.to_owned());
            }
            continue;
        }
        let seq = v["seq"].as_u64().unwrap_or(u64::MAX);
        if seq < seed_len {
            continue;
        }
        let at_ms = parse_ts(&v["time"]).unwrap_or(last_ts);
        last_ts = last_ts.max(at_ms);

        match kind {
            "session/title" => {
                if let Some(t) = d["title"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    meta.title = Some(t.to_owned());
                    touched = true;
                }
            }
            "user/message" if d["source"]["kind"] == "user" => {
                if meta.title.is_none() {
                    if let Some(text) = extract_text(&d["content"]) {
                        meta.title = Some(text.chars().take(72).collect());
                    }
                }
                touched = true;
            }
            "turn/start" => {
                status = SessionStatus::Running;
                activity = "DeepSeek 开始回合".to_string();
                touched = true;
            }
            "step/start" | "llm/retry-started" => {
                req_at = Some(at_ms);
            }
            "turn/end" => {
                touched = true;
                match d["reason"]["kind"].as_str() {
                    Some("completed") => {
                        status = SessionStatus::Done;
                        activity = "DeepSeek 回合已完成".to_string();
                    }
                    Some("error") => {
                        status = SessionStatus::Error;
                        meta.rate_limited = d["reason"]["error"]["code"] == "RATE_LIMIT";
                        activity = if meta.rate_limited {
                            "DeepSeek 速率受限 (429)".to_string()
                        } else {
                            "DeepSeek 执行出错".to_string()
                        };
                    }
                    _ => {}
                }
            }
            "assistant/message" | "assistant/attempt" | "assistant/chunk" => {
                touched = true;
                if kind == "assistant/message" {
                    let content = d["message"].get("content").unwrap_or(&d["content"]);
                    if let Some(reply) = extract_text(content) {
                        activity = reply.chars().take(100).collect();
                    }
                }
                let u = d.get("usage").filter(|x| x.is_object()).or_else(|| {
                    (d["chunk"]["type"] == "usage").then_some(&d["chunk"]["usage"])
                });
                if let Some(u) = u {
                    let inp = u["inputTokens"].as_u64().unwrap_or(0);
                    let out_raw = u["outputTokens"].as_u64().unwrap_or(0);
                    let reason = u["reasoningTokens"].as_u64().unwrap_or(0).min(out_raw);
                    let cache_r = u["cacheReadTokens"].as_u64().unwrap_or(0);
                    let cache_w = u["cacheWriteTokens"].as_u64().unwrap_or(0);
                    if inp + out_raw + cache_r + cache_w > 0 {
                        let dur = req_at.and_then(|r| u64::try_from(at_ms - r).ok()).filter(|&d| d > 0 && d <= 3_600_000);
                        meta.last_duration_ms = dur.or(meta.last_duration_ms);
                        let stable = d["turn"]
                            .as_i64()
                            .zip(d["step"].as_i64())
                            .map(|(t, s)| format!("t{t}:s{s}:L{line_no}"));
                        let event_key = make_event_key(
                            AgentKind::DeepSeek, &sid, stable.as_deref(), &stem, line_no,
                        );
                        out.usages.push(UsageDelta { tools: Vec::new(),
                            event_key, timestamp_ms: at_ms, agent: AgentKind::DeepSeek,
                            session_id: sid.clone(),
                            project: project_from_cwd(AgentKind::DeepSeek, meta.cwd.as_deref()),
                            model: meta.model.clone().unwrap_or_else(|| "deepseek-reasoner".into()),
                            input_tokens: inp, output_tokens: out_raw - reason, reasoning_tokens: reason,
                            cache_read_tokens: cache_r, cache_write_tokens: cache_w,
                            model_provider: meta.model_provider.clone(),
                            is_local_free: meta.is_local_free, duration_ms: dur,
                            context_window: None, compacted: false,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    if let Some(r) = req_at {
        tracker.custom_kv.insert(req_kv, r.to_string());
    }
    tracker.session_meta.insert(format!("deepseek:{sid}"), meta.clone());
    if touched {
        let mut delta = SessionDelta::new(AgentKind::DeepSeek, sid, status, activity, last_ts);
        delta.cwd = meta.cwd;
        delta.title_hint = meta.title;
        delta.model = meta.model;
        delta.parent_session_id = meta.parent_session_id;
        delta.rate_limited = meta.rate_limited;
        delta.last_duration_ms = meta.last_duration_ms;
        out.sessions.push(delta);
    }
}

pub(super) fn read_deepseek_route(ctx: &ScanContext) -> Option<(String, String)> {
    let default_endpoint = std::env::var("DEEPSEEK_BASE_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "https://api.deepseek.com".to_string());
    for root in dsh_roots(ctx) {
        if !root.is_dir() { continue; }
        let settings = accounts::yaml(&root.join("settings.yaml"))?;
        let route = &settings["llm-deepseek"];
        let endpoint = route["baseURL"].as_str().filter(|url| !url.trim().is_empty()).unwrap_or(&default_endpoint);
        let env_name = route["apiKeyEnv"].as_str().filter(|name| !name.trim().is_empty()).unwrap_or("DEEPSEEK_API_KEY");
        if let Ok(key) = std::env::var(env_name) {
            if !key.trim().is_empty() { return Some((endpoint.to_owned(), key)); }
        }
        let credentials = accounts::yaml(&root.join(".credentials.yaml"))?;
        if credentials["version"] == 1 {
            if let Some(key) = credentials["refs"][env_name].as_str().filter(|key| !key.trim().is_empty()) {
                return Some((endpoint.to_owned(), key.to_owned()));
            }
        }
        // A configured custom route with missing credentials cannot inherit a different home's key.
        if !route.is_null() { return None; }
    }
    let key = std::env::var("DEEPSEEK_API_KEY").ok().filter(|s| !s.trim().is_empty())?;
    Some((default_endpoint, key))
}

fn fetch_deepseek_balance(client: &Client, api_key: &str, now_ms: i64) -> Option<AccountQuotaView> {
    let resp = client.get(BALANCE_URL).bearer_auth(api_key).send().ok()?;
    if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
        return Some(AccountQuotaView {
            id: "deepseek:api".into(), agent: AgentKind::DeepSeek, provider: "DeepSeek".into(),
            account_label: Some("DeepSeek API".into()), plan: None, status: QuotaStatus::AuthRequired,
            windows: Vec::new(), balance: None, balance_currency: None,
            note: Some("DeepSeek API key rejected (401/403).".into()), updated_at_ms: now_ms, reset_credits: None,
        });
    }
    let body: Value = resp.error_for_status().ok()?.json().ok()?;
    parse_balance_json(&body, now_ms)
}

pub(crate) fn parse_balance_json(body: &Value, now_ms: i64) -> Option<AccountQuotaView> {
    let available = body["is_available"].as_bool()?;
    let rows = body["balance_infos"].as_array()?;
    let preferred = rows.iter().find(|r| r["currency"] == "CNY").or_else(|| rows.first())?;
    let currency = preferred["currency"].as_str()?.to_string();
    let balance = preferred["total_balance"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| preferred["total_balance"].as_f64())
        .filter(|amount| amount.is_finite())?;
    Some(AccountQuotaView {
        id: "deepseek:api".into(), agent: AgentKind::DeepSeek, provider: "DeepSeek".into(),
        account_label: Some("DeepSeek API".into()), plan: Some("Pay-as-you-go".into()),
        status: if available { QuotaStatus::Ok } else { QuotaStatus::RateLimited },
        windows: Vec::new(), balance: Some(balance), balance_currency: Some(currency),
        note: (!available).then(|| "DeepSeek balance unavailable for API calls.".into()),
        updated_at_ms: now_ms, reset_credits: None,
    })
}

fn parse_ts(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str().and_then(parse_rfc3339_ms))
}

fn extract_text(content: &Value) -> Option<String> {
    if let Some(s) = content.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(s.to_owned());
    }
    let joined = content
        .as_array()?
        .iter()
        .filter(|b| b.get("type").is_none_or(|t| t == "text"))
        .filter_map(|b| b["text"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!joined.is_empty()).then_some(joined)
}
