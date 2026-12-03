use crate::agents::common::{
    file_mtime_ms, is_recently_modified, make_event_key, parse_rfc3339_ms, project_from_cwd,
};
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext, ScanOutput, SessionDelta,
    TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::time::Duration;

const LIMITS_URL: &str = "https://api.factory.ai/api/billing/limits";
const SETTINGS_SUFFIX: &str = ".settings.json";
const MAX_SETTINGS_BYTES: u64 = 4 * 1024 * 1024;
const FIRST_LINE_LIMIT: u64 = 256 * 1024;
const ROUTERS: &[&str] = &["auto", "auto-fast"];

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for home in &ctx.homes {
        let root = home.join(".factory/sessions");
        if root.is_dir() {
            scan_sessions_dir(&root, tracker, &mut out);
        }
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let Some(key) = find_api_key(ctx) else { return Vec::new() };
    let Ok(client) = reqwest::blocking::Client::builder().timeout(Duration::from_secs(8)).build()
    else { return Vec::new() };

    let resp = client
        .get(LIMITS_URL)
        .header("Authorization", format!("Bearer {key}"))
        .header("Accept", "application/json")
        .header("X-Factory-Client", "cli")
        .send();

    match resp {
        Ok(r) if matches!(r.status().as_u16(), 401 | 403) => vec![AccountQuotaView {
            id: "droid:api-key".into(), agent: AgentKind::Droid, provider: "Factory Droid".into(),
            account_label: None, plan: None, status: QuotaStatus::AuthRequired,
            windows: Vec::new(), balance: None, balance_currency: None,
            note: Some("FACTORY_API_KEY rejected; update key at app.factory.ai".into()),
            updated_at_ms: ctx.now_ms, reset_credits: None,
        }],
        Ok(r) if r.status().is_success() => r
            .json::<Value>()
            .ok()
            .and_then(|body| parse_limits_response(&body, ctx.now_ms))
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn scan_sessions_dir(root: &Path, tracker: &mut TrackerState, out: &mut ScanOutput) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() { stack.push(p); continue; }
            let Some(id) = p.file_name().and_then(|s| s.to_str()).and_then(|n| n.strip_suffix(SETTINGS_SUFFIX)) else { continue };
            if id.is_empty() || id.starts_with('.') || !is_recently_modified(&p, 24 * 3600) { continue; }
            scan_one_session(&p, id, tracker, out);
        }
    }
}

fn scan_one_session(settings_path: &Path, raw_id: &str, tracker: &mut TrackerState, out: &mut ScanOutput) {
    let mut bytes = Vec::new();
    let Ok(file) = File::open(settings_path) else { return };
    if file.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 > MAX_SETTINGS_BYTES {
        return;
    }
    let Ok(settings) = serde_json::from_slice::<Value>(&bytes) else { return };
    if !settings.is_object() { return; }

    let settings_mtime = file_mtime_ms(settings_path);
    let transcript_path = settings_path.with_file_name(format!("{raw_id}.jsonl"));
    let start = read_session_start(&transcript_path);
    let updated_ms = if transcript_path.is_file() {
        file_mtime_ms(&transcript_path).max(settings_mtime)
    } else {
        settings_mtime
    };

    let session_id = format!("droid:{raw_id}");
    let title = str_trim(&start["title"]).map(str::to_owned);
    let cwd = str_trim(&start["cwd"]).map(str::to_owned);
    let parent = str_trim(&start["parentSessionId"])
        .or_else(|| str_trim(&start["parent_session_id"]))
        .map(|p| format!("droid:{p}"));
    let model = resolve_model(&settings);

    let tok = &settings["tokenUsage"];
    let cur = (
        tok["inputTokens"].as_u64().unwrap_or(0),
        tok["outputTokens"].as_u64().unwrap_or(0),
        tok["thinkingTokens"].as_u64().unwrap_or(0),
        tok["cacheReadTokens"].as_u64().unwrap_or(0),
        tok["cacheCreationTokens"].as_u64().unwrap_or(0),
    );
    let prev = tracker.cumulative_tokens.get(&session_id).copied().unwrap_or((0, 0, 0, 0, 0));
    let (d_in, d_out, d_reason, d_cr, d_cw) = (
        cur.0.saturating_sub(prev.0),
        cur.1.saturating_sub(prev.1),
        cur.2.saturating_sub(prev.2),
        cur.3.saturating_sub(prev.3),
        cur.4.saturating_sub(prev.4),
    );

    if d_in > 0 || d_out > 0 || d_reason > 0 || d_cr > 0 || d_cw > 0 {
        tracker.cumulative_tokens.insert(
            session_id.clone(),
            (cur.0.max(prev.0), cur.1.max(prev.1), cur.2.max(prev.2), cur.3.max(prev.3), cur.4.max(prev.4)),
        );
        let stable = format!("tot-{}", cur.0 + cur.1 + cur.2 + cur.3 + cur.4);
        out.usages.push(UsageDelta { tools: Vec::new(),
            event_key: make_event_key(AgentKind::Droid, &session_id, Some(&stable), raw_id, 1),
            timestamp_ms: updated_ms, agent: AgentKind::Droid, session_id: session_id.clone(),
            project: project_from_cwd(AgentKind::Droid, cwd.as_deref()), model: model.clone(),
            input_tokens: d_in, output_tokens: d_out, reasoning_tokens: d_reason,
            cache_read_tokens: d_cr, cache_write_tokens: d_cw,
            model_provider: None, is_local_free: false, duration_ms: None,
            context_window: None, compacted: false,
        });
    }

    let mut delta = SessionDelta::new(
        AgentKind::Droid, session_id, SessionStatus::Running,
        format!("Factory Droid 会话 ({model})"), updated_ms,
    );
    delta.cwd = cwd;
    delta.title_hint = title;
    delta.parent_session_id = parent;
    delta.model = Some(model);
    out.sessions.push(delta);
}

fn read_session_start(path: &Path) -> Value {
    let Ok(file) = File::open(path) else { return Value::Null };
    let mut line = Vec::new();
    if BufReader::new(file.take(FIRST_LINE_LIMIT)).read_until(b'\n', &mut line).is_err() {
        return Value::Null;
    }
    serde_json::from_slice::<Value>(&line).ok().filter(|v| v["type"] == "session_start").unwrap_or(Value::Null)
}

pub(crate) fn resolve_model(settings: &Value) -> String {
    let mut model = str_trim(&settings["model"]).unwrap_or("claude-sonnet-4");
    if ROUTERS.contains(&model) {
        model = str_trim(&settings["effectiveFactoryRouterModel"]["modelId"]).unwrap_or(model);
    }
    match model.strip_prefix("custom:") {
        Some(custom) => normalize_custom_model(custom),
        None => model.to_owned(),
    }
}

fn normalize_custom_model(custom: &str) -> String {
    let (mut out, mut depth, mut labelled) = (String::new(), 0u32, false);
    for c in custom.chars() {
        match c {
            '[' => { depth += 1; labelled = true; }
            ']' if depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            c if c.is_whitespace() => out.push('-'),
            c => out.extend(c.to_lowercase()),
        }
    }
    let mut parts: Vec<&str> = out.split('-').filter(|p| !p.is_empty()).collect();
    if labelled && parts.len() > 1 && parts.last().is_some_and(|p| p.bytes().all(|b| b.is_ascii_digit())) {
        parts.pop();
    }
    if parts.is_empty() { custom.to_owned() } else { parts.join("-") }
}

fn find_api_key(ctx: &ScanContext) -> Option<String> {
    if let Some(k) = std::env::var("FACTORY_API_KEY").ok().and_then(|v| clean_key(&v)) {
        return Some(k);
    }
    ctx.homes
        .iter()
        .find_map(|h| fs::read_to_string(h.join(".factory/.env")).ok().and_then(|t| parse_dotenv_key(&t)))
}

pub(crate) fn parse_dotenv_key(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') { return None; }
        let line = line.strip_prefix("export ").map_or(line, str::trim_start);
        let (k, v) = line.split_once('=')?;
        (k.trim() == "FACTORY_API_KEY").then(|| clean_key(v)).flatten()
    })
}

fn clean_key(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'').trim();
    (!trimmed.is_empty() && !trimmed.bytes().any(|b| b.is_ascii_control())).then(|| trimmed.to_owned())
}

pub(crate) fn parse_limits_response(body: &Value, now_ms: i64) -> Option<AccountQuotaView> {
    if !body.is_object() { return None; }
    let mut windows = Vec::new();
    for (pool, prefix) in [("standard", ""), ("core", "Core ")] {
        let limits = &body["limits"][pool];
        if !limits.is_object() { continue; }
        for (key, label) in [("fiveHour", "5h"), ("weekly", "Weekly"), ("monthly", "Monthly")] {
            let w = &limits[key];
            let Some(raw_used) = w["usedPercent"].as_f64().filter(|n| n.is_finite()) else { continue };
            let rem_secs = w["secondsRemaining"].as_f64().filter(|n| n.is_finite());
            let end_ms = parse_window_end(&w["windowEnd"]);
            let reset_ms = rem_secs
                .filter(|&s| s > 0.0)
                .map(|s| now_ms + (s * 1000.0) as i64)
                .or_else(|| end_ms.filter(|&e| e > now_ms));
            let used_pct = if reset_ms.is_none() && end_ms.is_some() && rem_secs.is_none() {
                0.0
            } else {
                raw_used.clamp(0.0, 100.0)
            };
            windows.push(QuotaWindow {
                label: format!("{prefix}{label}"), used_pct: Some(used_pct),
                remaining_pct: Some((100.0 - used_pct).clamp(0.0, 100.0)),
                used: None, limit: None, unit: Some("%".into()), resets_at_ms: reset_ms,
            });
        }
    }
    let balance = body["extraUsageBalanceCents"]
        .as_f64()
        .filter(|n| n.is_finite() && (*n > 0.0 || body["extraUsageAllowed"] == true))
        .map(|cents| cents / 100.0);

    Some(AccountQuotaView {
        id: "droid:api-key".into(), agent: AgentKind::Droid, provider: "Factory Droid".into(),
        account_label: None, plan: None, status: QuotaStatus::Ok, windows,
        balance, balance_currency: balance.map(|_| "USD".into()), note: None, updated_at_ms: now_ms, reset_credits: None,
    })
}

fn parse_window_end(val: &Value) -> Option<i64> {
    if let Some(n) = val
        .as_f64()
        .or_else(|| val.as_str()?.trim().parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n > 0.0)
    {
        return Some(if n > 1e12 { n as i64 } else { (n * 1000.0) as i64 });
    }
    val.as_str().and_then(parse_rfc3339_ms)
}

fn str_trim(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}
