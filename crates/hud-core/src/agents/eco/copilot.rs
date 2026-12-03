use crate::agents::common::{
    is_recently_modified, make_event_key, parse_rfc3339_ms, project_from_cwd,
    read_jsonl_incremental,
};
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext, ScanOutput, SessionDelta,
    TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

const COPILOT_USER_URL: &str = "https://api.github.com/copilot_internal/user";

fn copilot_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if let Some(d) = std::env::var_os("COPILOT_HOME") {
        let p = PathBuf::from(d);
        if p.is_dir() && seen.insert(p.clone()) {
            out.push(p);
        }
    }
    for home in &ctx.homes {
        let p = home.join(".copilot");
        if p.is_dir() && seen.insert(p.clone()) {
            out.push(p);
        }
    }
    out
}

/// Scans `~/.copilot/session-state/<session-id>/events.jsonl` incrementally.
pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for root in copilot_roots(ctx) {
        let Ok(entries) = fs::read_dir(root.join("session-state")) else { continue };
        for entry in entries.flatten() {
            let dir = entry.path();
            let events_path = dir.join("events.jsonl");
            if !dir.is_dir() || !events_path.is_file() || !is_recently_modified(&events_path, 30 * 60) {
                continue;
            }
            let sid = dir.file_name().and_then(|s| s.to_str()).unwrap_or("copilot-session");
            let lines = read_jsonl_incremental(&events_path, tracker);
            if !lines.is_empty() {
                parse_copilot_events(&lines, sid, tracker, &mut out);
            }
        }
    }
    out
}

/// Parses GitHub Copilot CLI `events.jsonl` lines (`session.start`, `user.message`,
/// `assistant.turn_start`, `abort`, `session.shutdown` with `modelMetrics`).
pub fn parse_copilot_events(
    lines: &[(u64, String)],
    raw_session_id: &str,
    tracker: &mut TrackerState,
    out: &mut ScanOutput,
) {
    let session_id = format!("copilot:{raw_session_id}");
    let prev = tracker.session_meta.get(&session_id).cloned().unwrap_or_default();
    let mut cwd = prev.cwd;
    let mut title = prev.title;
    let mut model = prev.model;
    let mut status = SessionStatus::Running;
    let mut activity = "GitHub Copilot 会话活动中".to_string();
    let mut latest_ms = 0i64;

    for (line_no, raw) in lines {
        let Ok(v) = serde_json::from_str::<Value>(raw) else { continue };
        let at_ms = v["timestamp"].as_str().and_then(parse_rfc3339_ms).or_else(|| v["timestamp"].as_i64()).unwrap_or(0);
        if at_ms > 0 {
            latest_ms = latest_ms.max(at_ms);
        }
        let d = &v["data"];
        let kind = v["type"].as_str().unwrap_or("");
        if kind == "session.start" && cwd.is_none() {
            cwd = d["context"]["cwd"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        }
        if let Some(m) = d["selectedModel"].as_str().or_else(|| d["newModel"].as_str()).filter(|s| !s.is_empty() && *s != "auto") {
            model = Some(m.to_string());
        }
        match kind {
            "user.message" | "assistant.turn_start" => {
                if kind == "user.message" && title.is_none() {
                    title = d["content"].as_str().or_else(|| d["text"].as_str()).or_else(|| d["message"].as_str())
                        .and_then(|s| crate::agents::title_clean::sanitize_title(s, 80));
                }
                status = SessionStatus::Running;
                activity = "GitHub Copilot 正在生成响应".to_string();
            }
            "abort" => {
                status = SessionStatus::Idle;
                activity = "GitHub Copilot 回合已中止".to_string();
            }
            "session.shutdown" => {
                status = SessionStatus::Done;
                activity = "GitHub Copilot 会话已结束".to_string();
                let turn = v["id"].as_str().map(str::to_string).unwrap_or_else(|| format!("L{line_no}"));
                for (raw_model, entry) in d["modelMetrics"].as_object().into_iter().flatten() {
                    let u = &entry["usage"];
                    let (t_in, t_out, t_read) = (
                        u["inputTokens"].as_u64().unwrap_or(0),
                        u["outputTokens"].as_u64().unwrap_or(0),
                        u["cacheReadTokens"].as_u64().unwrap_or(0),
                    );
                    let pk = format!("copilot:peak:{session_id}:{raw_model}");
                    let p = tracker.cumulative_tokens.get(&pk).copied().unwrap_or_default();
                    let d_in = t_in.saturating_sub(p.0);
                    let d_out = t_out.saturating_sub(p.1);
                    let d_read = t_read.saturating_sub(p.3).min(d_in);
                    tracker.cumulative_tokens.insert(pk, (t_in.max(p.0), t_out.max(p.1), 0, t_read.max(p.3), 0));
                    if d_in + d_out == 0 {
                        continue;
                    }
                    let stable = format!("shutdown:{turn}:{raw_model}");
                    let event_key = make_event_key(AgentKind::Copilot, &session_id, Some(&stable), raw_session_id, *line_no);
                    if tracker.seen_ids.insert(event_key.clone()) {
                        let used_model = if raw_model.is_empty() || raw_model == "auto" {
                            d["currentModel"].as_str().map(str::to_string).or_else(|| model.clone()).unwrap_or_else(|| "gpt-5".into())
                        } else {
                            raw_model.clone()
                        };
                        out.usages.push(UsageDelta { tools: Vec::new(),
                            event_key,
                            timestamp_ms: at_ms,
                            agent: AgentKind::Copilot,
                            session_id: session_id.clone(),
                            project: project_from_cwd(AgentKind::Copilot, cwd.as_deref()),
                            model: used_model,
                            input_tokens: d_in - d_read,
                            output_tokens: d_out,
                            reasoning_tokens: 0,
                            cache_read_tokens: d_read,
                            cache_write_tokens: 0,
                            model_provider: Some("github".to_string()),
                            is_local_free: false,
                            duration_ms: None,
                            context_window: None,
                            compacted: false,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    if latest_ms > 0 {
        let meta = tracker.session_meta.entry(session_id.clone()).or_default();
        meta.cwd = cwd.clone();
        meta.title = title.clone();
        meta.model = model.clone();
        let mut delta = SessionDelta::new(AgentKind::Copilot, session_id, status, activity, latest_ms);
        delta.cwd = cwd;
        delta.title_hint = title;
        delta.model = model;
        delta.client_surface = Some("CLI".to_string());
        out.sessions.push(delta);
    }
}

fn parse_reset_ms(v: &Value) -> Option<i64> {
    let s = v.as_str()?.trim();
    parse_rfc3339_ms(s).or_else(|| {
        chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .ok()?
            .and_hms_opt(0, 0, 0)
            .map(|d| d.and_utc().timestamp_millis())
    })
}

/// Parses `https://api.github.com/copilot_internal/user` into `AccountQuotaView`.
pub fn parse_copilot_quota(
    body: &Value,
    account_label: Option<String>,
    now_ms: i64,
) -> Option<AccountQuotaView> {
    let default_reset = parse_reset_ms(&body["quota_reset_date_utc"]).or_else(|| parse_reset_ms(&body["quota_reset_date"]));
    let mut windows = Vec::new();
    let unit = if body["token_based_billing"] == true { "credits" } else { "requests" };

    for (key, item) in body["quota_snapshots"].as_object().into_iter().flatten() {
        if item["unlimited"] == true {
            continue;
        }
        let cap = item["entitlement"].as_f64();
        let rem = item["remaining"].as_f64().or_else(|| item["quota_remaining"].as_f64());
        if cap == Some(0.0) && rem == Some(0.0) {
            continue;
        }
        let Some(left_pct) = item["percent_remaining"].as_f64().or_else(|| {
            cap.filter(|c| *c > 0.0).zip(rem).map(|(c, r)| (r / c * 100.0).clamp(0.0, 100.0))
        }) else {
            continue;
        };
        let used_pct = (100.0 - left_pct).clamp(0.0, 100.0);
        let label = match key.as_str() {
            "premium_interactions" | "premium_models" => "Premium requests",
            "chat" => "Chat",
            "completions" => "Completions",
            other => other,
        };
        let resets_at_ms = item["quota_reset_at"].as_f64().filter(|n| *n > 0.0).map(|s| (s * 1000.0) as i64).or(default_reset);
        windows.push(QuotaWindow {
            label: label.to_string(),
            used_pct: Some(used_pct),
            remaining_pct: Some(left_pct.clamp(0.0, 100.0)),
            used: cap.zip(rem).map(|(c, r)| (c - r).max(0.0)),
            limit: cap,
            unit: Some(unit.to_string()),
            resets_at_ms,
        });
    }

    let plan = body["access_type_sku"]
        .as_str()
        .map(|s| match s.trim().to_ascii_lowercase().as_str() {
            "free_limited_copilot" => "Free".into(),
            "monthly_subscriber_quota" | "yearly_subscriber_quota" => "Pro".into(),
            "plus_monthly_subscriber_quota" | "plus_yearly_subscriber_quota" => "Pro+".into(),
            "copilot_for_business_seat_quota" => "Business".into(),
            "copilot_enterprise_seat_quota" => "Enterprise".into(),
            other => other.to_string(),
        })
        .or_else(|| body["copilot_plan"].as_str().map(str::to_string));
    if windows.is_empty() && plan.is_none() {
        return None;
    }
    let status = if windows.iter().any(|w| w.used_pct.unwrap_or(0.0) >= 100.0) {
        QuotaStatus::RateLimited
    } else {
        QuotaStatus::Ok
    };
    Some(AccountQuotaView {
        id: format!("copilot:{}", account_label.as_deref().unwrap_or("github")),
        agent: AgentKind::Copilot,
        provider: "GitHub Copilot".to_string(),
        account_label,
        plan,
        status,
        windows,
        balance: None,
        balance_currency: None,
        note: None,
        updated_at_ms: now_ms, reset_credits: None,
    })
}

fn discover_github_tokens(ctx: &ScanContext) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |raw: &str| {
        let t = raw.trim().trim_matches(['\'', '"']);
        if !t.is_empty() && !t.contains(['\r', '\n']) && seen.insert(t.to_string()) {
            tokens.push(t.to_string());
        }
    };
    for var in ["GH_TOKEN", "GITHUB_TOKEN"] {
        if let Ok(v) = std::env::var(var) {
            push(&v);
        }
    }
    if let Some(cred) = crate::agents::crypto::read_generic_credential("gh:github.com:") {
        push(&cred);
    }
    let mut files: Vec<PathBuf> = Vec::new();
    if let Some(local) = &ctx.local_appdata {
        files.extend(["apps.json", "hosts.json"].map(|n| local.join("github-copilot").join(n)));
    }
    for home in &ctx.homes {
        files.extend(["apps.json", "hosts.json"].map(|n| home.join(".config").join("github-copilot").join(n)));
    }
    for path in files {
        if let Ok(Value::Object(map)) = fs::read_to_string(&path)
            .and_then(|s| serde_json::from_str::<Value>(&s).map_err(std::io::Error::other))
        {
            for (k, v) in map {
                if k == "github.com" || k.starts_with("github.com:") {
                    if let Some(tok) = v["oauth_token"].as_str() {
                        push(tok);
                    }
                }
            }
        }
    }
    tokens
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let tokens = discover_github_tokens(ctx);
    if tokens.is_empty() {
        return Vec::new();
    }
    let Ok(client) = reqwest::blocking::Client::builder().timeout(Duration::from_secs(8)).build() else {
        return Vec::new();
    };
    for token in tokens {
        let Ok(resp) = client
            .get(COPILOT_USER_URL)
            .header("Authorization", format!("token {token}"))
            .header("Editor-Version", "vscode/1.96.2")
            .header("User-Agent", "GitHubCopilotChat/0.26.7")
            .header("X-Github-Api-Version", "2025-04-01")
            .send()
        else {
            continue;
        };
        if resp.status().is_success() {
            if let Ok(body) = resp.json::<Value>() {
                let label = body["login"].as_str().map(str::to_string);
                if let Some(view) = parse_copilot_quota(&body, label, ctx.now_ms) {
                    return vec![view];
                }
            }
        }
    }
    Vec::new()
}
