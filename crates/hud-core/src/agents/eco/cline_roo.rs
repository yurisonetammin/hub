use crate::agents::common::{
    is_local_provider_url, is_recently_modified, make_event_key, parse_rfc3339_ms,
    project_from_cwd,
};
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext, ScanOutput, SessionDelta,
    TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const ROO_GROSS_FROM_MS: i64 = 1_762_041_600_000;
const CLINE_USAGE_URL: &str = "https://api.cline.bot/api/v1/users/me/plan/usage-limits";
const EDITORS: [&str; 7] = [
    "Code", "Code - Insiders", "VSCodium", "Cursor", "Windsurf", "Positron", "Antigravity",
];

fn count(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| v.as_f64().filter(|n| n.is_finite() && *n >= 0.0).map(|n| n as u64))
        .unwrap_or(0)
}

fn time_ms(v: &Value) -> Option<i64> {
    let at = match v {
        Value::Number(n) => n.as_f64().map(|x| x as i64),
        Value::String(s) => parse_rfc3339_ms(s),
        _ => None,
    }?;
    (at > 0).then_some(at)
}

fn read_json_bounded(path: &Path, limit: u64) -> Option<Value> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    serde_json::from_str::<Value>(&fs::read_to_string(path).ok()?).ok()
}

fn normalize_provider(raw: Option<&str>) -> Option<String> {
    let p = raw.map(str::trim).filter(|s| !s.is_empty())?.to_ascii_lowercase();
    Some(match p.as_str() {
        "openai-native" => "openai",
        "openai" => "openai-compatible",
        "gemini" => "google",
        "moonshot" => "moonshotai",
        "qwen" => "alibaba",
        other => other,
    }.to_string())
}

fn push_usage(
    tracker: &mut TrackerState,
    out: &mut ScanOutput,
    kind: AgentKind,
    session_id: &str,
    stable: &str,
    stem: &str,
    line_no: u64,
    at: i64,
    cwd: Option<&str>,
    model: String,
    provider: Option<String>,
    tokens: (u64, u64, u64, u64, u64),
    duration_ms: Option<u64>,
) {
    let (input, output, reasoning, read, write) = tokens;
    if input + output + reasoning + read + write == 0 {
        return;
    }
    let event_key = make_event_key(kind, session_id, Some(stable), stem, line_no);
    if !tracker.seen_ids.insert(event_key.clone()) {
        return;
    }
    let is_local_free = provider.as_deref().is_some_and(is_local_provider_url);
    out.usages.push(UsageDelta { tools: Vec::new(),
        event_key, timestamp_ms: at, agent: kind, session_id: session_id.to_string(),
        project: project_from_cwd(kind, cwd), model, input_tokens: input, output_tokens: output,
        reasoning_tokens: reasoning, cache_read_tokens: read, cache_write_tokens: write,
        model_provider: provider, is_local_free, duration_ms, context_window: None, compacted: false,
    });
}

/// Parses a Cline 4 session file (`<id>.messages.json` or subagent `<agent>.messages.json`).
pub fn parse_cline_v4_session(path: &Path, tracker: &mut TrackerState, out: &mut ScanOutput) {
    let (Some(folder), Some(stem)) = (
        path.parent(),
        path.file_name().and_then(|s| s.to_str()).and_then(|n| n.strip_suffix(".messages.json")),
    ) else {
        return;
    };
    let Some(root) = folder.file_name().and_then(|s| s.to_str()) else { return };
    let Some(file_val) = read_json_bounded(path, 32 * 1024 * 1024) else { return };

    let raw_id = file_val["sessionId"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| if stem == root { root.into() } else { format!("{root}__{stem}") });
    let manifest = read_json_bounded(&folder.join(format!("{root}.json")), 4 * 1024 * 1024).unwrap_or(Value::Null);
    let own = raw_id == root;
    let session_id = format!("cline:{raw_id}");
    let title = own.then(|| {
        manifest["metadata"]["title"].as_str().or_else(|| manifest["prompt"].as_str())
            .map(|s| s.trim().chars().take(60).collect::<String>())
            .filter(|s| !s.is_empty())
    }).flatten();
    let cwd = manifest["cwd"].as_str().or_else(|| manifest["workspace_root"].as_str()).map(str::to_string);
    let sess_model = manifest["model"].as_str().map(str::to_string);
    let sess_provider = manifest["provider"].as_str().map(str::to_string);

    let (mut latest_ms, mut latest_model, mut prev_user_ts) = (0i64, sess_model.clone(), None);
    for (idx, msg) in file_val["messages"].as_array().map(Vec::as_slice).unwrap_or(&[]).iter().enumerate() {
        let at = time_ms(&msg["ts"]);
        let role = msg["role"].as_str().unwrap_or("");
        if let Some(t) = at {
            latest_ms = latest_ms.max(t);
            if role == "user" {
                prev_user_ts = Some(t);
            }
        }
        let (Some(at), true) = (at, role == "assistant" && msg["metrics"].is_object()) else { continue };
        let m = &msg["metrics"];
        let (read, write) = (count(&m["cacheReadTokens"]), count(&m["cacheWriteTokens"]));
        let input = count(&m["inputTokens"]).saturating_sub(read).saturating_sub(write);
        let (output, reasoning) = (count(&m["outputTokens"]), count(&m["reasoningTokens"]));
        let model = msg["modelInfo"]["id"].as_str().map(str::to_string).or_else(|| sess_model.clone()).unwrap_or_else(|| "Unknown".into());
        if model != "Unknown" {
            latest_model = Some(model.clone());
        }
        let provider = normalize_provider(msg["modelInfo"]["provider"].as_str().or(sess_provider.as_deref()));
        let stable = msg["id"].as_str().filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| idx.to_string());
        let dur = prev_user_ts.map(|s| at - s).filter(|d| *d > 0 && *d < 30 * 60 * 1000).map(|d| d as u64);
        push_usage(tracker, out, AgentKind::Cline, &session_id, &stable, stem, idx as u64 + 1, at, cwd.as_deref(), model, provider, (input, output, reasoning, read, write), dur);
    }
    if latest_ms > 0 {
        let mut delta = SessionDelta::new(AgentKind::Cline, session_id, SessionStatus::Done, "Cline 会话", latest_ms);
        delta.title_hint = title;
        delta.cwd = cwd;
        delta.parent_session_id = (!own).then(|| format!("cline:{root}"));
        delta.model = latest_model;
        delta.client_surface = Some("IDE".to_string());
        out.sessions.push(delta);
    }
}

/// Parses a classic Cline 3 or Roo Code task (`tasks/<id>/ui_messages.json`).
pub fn parse_classic_task(ui_path: &Path, kind: AgentKind, tracker: &mut TrackerState, out: &mut ScanOutput) {
    let Some(folder) = ui_path.parent() else { return };
    let Some(task_id) = folder.file_name().and_then(|s| s.to_str()) else { return };
    let Some(Value::Array(messages)) = read_json_bounded(ui_path, 32 * 1024 * 1024) else { return };
    let prefix = if kind == AgentKind::RooCode { "roo-code" } else { "cline" };
    let session_id = format!("{prefix}:{task_id}");

    let item = read_json_bounded(&folder.join("history_item.json"), 4 * 1024 * 1024).unwrap_or(Value::Null);
    let cwd = item["workspace"].as_str().map(str::to_string);
    let parent_id = item["parentTaskId"].as_str().filter(|s| !s.is_empty()).map(|p| format!("{prefix}:{p}"));
    let mut title = item["task"].as_str().map(|s| s.trim().chars().take(60).collect::<String>()).filter(|s| !s.is_empty());
    let (mut latest_ms, mut latest_model) = (0i64, None);

    for (idx, msg) in messages.iter().enumerate() {
        let say = msg["say"].as_str().unwrap_or("");
        if say == "task" && title.is_none() {
            title = msg["text"].as_str().map(|s| s.trim().chars().take(60).collect::<String>()).filter(|s| !s.is_empty());
            continue;
        }
        if say != "api_req_started" {
            continue;
        }
        let (Some(at), Some(written)) = (time_ms(&msg["ts"]), msg["text"].as_str()) else { continue };
        latest_ms = latest_ms.max(at);
        let Ok(c) = serde_json::from_str::<Value>(written) else { continue };
        let (raw_in, out_tok, read, write) = (count(&c["tokensIn"]), count(&c["tokensOut"]), count(&c["cacheReads"]), count(&c["cacheWrites"]));
        let prov_raw = msg["modelInfo"]["providerId"].as_str();
        let gross = if kind == AgentKind::RooCode {
            at >= ROO_GROSS_FROM_MS
                || c["apiProtocol"].as_str().and_then(|p| p.rsplit('/').next()).is_some_and(|p| p.eq_ignore_ascii_case("openai"))
        } else {
            prov_raw.is_some_and(|p| p.trim().eq_ignore_ascii_case("openai"))
        };
        let input = if gross { raw_in.saturating_sub(read).saturating_sub(write) } else { raw_in };
        let model = msg["modelInfo"]["modelId"].as_str().filter(|s| !s.is_empty()).unwrap_or("Unknown").to_string();
        if model != "Unknown" {
            latest_model = Some(model.clone());
        }
        push_usage(tracker, out, kind, &session_id, &at.to_string(), task_id, idx as u64 + 1, at, cwd.as_deref(), model, normalize_provider(prov_raw), (input, out_tok, 0, read, write), None);
    }
    if latest_ms > 0 {
        let mut delta = SessionDelta::new(kind, session_id, SessionStatus::Done, format!("{} 任务", kind.label()), latest_ms);
        delta.title_hint = title;
        delta.cwd = cwd;
        delta.parent_session_id = parent_id;
        delta.model = latest_model;
        delta.client_surface = Some("IDE".to_string());
        out.sessions.push(delta);
    }
}

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    let mut seen = HashSet::new();
    let mut v4_dirs: Vec<PathBuf> = std::env::var_os("CLINE_SESSION_DATA_DIR").into_iter().map(PathBuf::from).collect();
    if let Some(d) = std::env::var_os("CLINE_DATA_DIR") {
        v4_dirs.push(PathBuf::from(d).join("sessions"));
    }
    v4_dirs.extend(ctx.homes.iter().map(|h| h.join(".cline").join("data").join("sessions")));
    for root in v4_dirs {
        let Ok(entries) = fs::read_dir(&root) else { continue };
        for dir in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir() && seen.insert(p.clone())) {
            for f in fs::read_dir(&dir).into_iter().flatten().flatten() {
                let p = f.path();
                if p.file_name().and_then(|s| s.to_str()).is_some_and(|n| n.ends_with(".messages.json"))
                    && is_recently_modified(&p, 30 * 60)
                {
                    parse_cline_v4_session(&p, tracker, &mut out);
                }
            }
        }
    }
    let mut task_roots: Vec<(AgentKind, PathBuf)> = ctx.homes.iter().map(|h| (AgentKind::Cline, h.join(".cline").join("data").join("tasks"))).collect();
    if let Some(appdata) = &ctx.appdata {
        for ed in EDITORS {
            let gs = appdata.join(ed).join("User").join("globalStorage");
            task_roots.push((AgentKind::Cline, gs.join("saoudrizwan.claude-dev").join("tasks")));
            task_roots.push((AgentKind::RooCode, gs.join("rooveterinaryinc.roo-cline").join("tasks")));
        }
    }
    for (kind, root) in task_roots {
        for entry in fs::read_dir(&root).into_iter().flatten().flatten() {
            let ui = entry.path().join("ui_messages.json");
            if ui.is_file() && is_recently_modified(&ui, 30 * 60) {
                parse_classic_task(&ui, kind, tracker, &mut out);
            }
        }
    }
    out
}

/// Parses ClinePass `/api/v1/users/me/plan/usage-limits` JSON into `AccountQuotaView`.
pub fn parse_cline_pass_limits(body: &Value, account_id: &str, email: Option<String>, now_ms: i64) -> Option<AccountQuotaView> {
    if body["success"] != true {
        return None;
    }
    let mut windows = Vec::new();
    for lim in body["data"]["limits"].as_array()? {
        let label = match lim["type"].as_str().unwrap_or("") {
            "five_hour" => "5-hour limit",
            "weekly" => "Weekly limit",
            "monthly" => "Monthly limit",
            _ => continue,
        };
        let Some(pct) = lim["percentUsed"].as_f64().filter(|n| n.is_finite()) else { continue };
        let clamped = pct.clamp(0.0, 100.0);
        windows.push(QuotaWindow {
            label: label.to_string(),
            used_pct: Some(clamped),
            remaining_pct: Some((100.0 - clamped).max(0.0)),
            used: None,
            limit: None,
            unit: Some("%".to_string()),
            resets_at_ms: lim["resetsAt"].as_str().and_then(parse_rfc3339_ms),
        });
    }
    let status = if windows.iter().any(|w| w.used_pct.unwrap_or(0.0) >= 100.0) {
        QuotaStatus::RateLimited
    } else if windows.is_empty() {
        QuotaStatus::Unavailable
    } else {
        QuotaStatus::Ok
    };
    Some(AccountQuotaView {
        id: format!("cline:{account_id}"), agent: AgentKind::Cline, provider: "ClinePass".into(),
        account_label: email, plan: (!windows.is_empty()).then(|| "ClinePass".into()),
        status, windows, balance: None, balance_currency: None, note: None, updated_at_ms: now_ms, reset_credits: None,
    })
}

fn jwt_exp_ms(token: &str) -> Option<i64> {
    let v: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(token.split('.').nth(1)?).ok()?).ok()?;
    v["exp"].as_f64().map(|s| (s * 1000.0) as i64)
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let mut paths: Vec<PathBuf> = std::env::var_os("CLINE_DATA_DIR")
        .into_iter()
        .map(|d| PathBuf::from(d).join("settings").join("providers.json"))
        .collect();
    paths.extend(ctx.homes.iter().map(|h| h.join(".cline").join("data").join("settings").join("providers.json")));
    let settings = paths.iter().find_map(|p| read_json_bounded(p, 1024 * 1024))
        .map(|v| v["providers"]["cline"]["settings"].clone())
        .unwrap_or(Value::Null);
    let auth = &settings["auth"];
    let email = auth["metadata"]["userInfo"]["email"].as_str().map(str::to_string);
    let acct_id = auth["accountId"].as_str().or(email.as_deref()).unwrap_or("default").to_string();

    let token = if let Some(access) = auth["accessToken"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let bare = access.strip_prefix("workos:").unwrap_or(access);
        if auth["expiresAt"].as_i64().or_else(|| jwt_exp_ms(bare)).is_some_and(|e| e <= ctx.now_ms + 60_000) {
            return vec![AccountQuotaView {
                id: format!("cline:{acct_id}"), agent: AgentKind::Cline, provider: "ClinePass".into(),
                account_label: email, plan: None, status: QuotaStatus::Unavailable, windows: vec![],
                balance: None, balance_currency: None,
                note: Some("Cline renews its sign-in the next time it runs; ClinePass updates then.".into()), updated_at_ms: ctx.now_ms, reset_credits: None,
            }];
        }
        format!("workos:{bare}")
    } else if let Some(k) = settings["apiKey"].as_str().or_else(|| auth["apiKey"].as_str()).map(str::to_string)
        .or_else(|| std::env::var("CLINE_API_KEY").ok())
        .map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    {
        k
    } else {
        return Vec::new();
    };

    let Ok(client) = reqwest::blocking::Client::builder().timeout(Duration::from_secs(8)).build() else { return Vec::new() };
    let Ok(resp) = client.get(CLINE_USAGE_URL).header("Authorization", format!("Bearer {token}")).send() else { return Vec::new() };
    resp.status().is_success()
        .then(|| resp.json::<Value>().ok())
        .flatten()
        .and_then(|body| parse_cline_pass_limits(&body, &acct_id, email, ctx.now_ms))
        .into_iter()
        .collect()
}
