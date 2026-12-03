//! Codex rate-limit snapshot parsing from rollout `token_count` events AND
//! shared rate-limit bucket/window formatter used by both `app-server` and
//! session-log fallback readers.
use super::providers::{codex_client_display, codex_client_surface};
use super::transcript::{is_zstd_rollout, recent_day_dirs, rollout_segment};
use crate::agents::common::{file_mtime_ms, parse_rfc3339_ms, read_zstd_to_string};
use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow};
use crate::protocol::AgentKind;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const HEAD_BYTES: usize = 192 * 1024;
const TAIL_BYTES: usize = 256 * 1024;
const MAX_DAYS: usize = 10;
const MAX_LOGS: usize = 8;

/// Reads the latest rate-limit windows recorded by each ChatGPT workspace
/// account in `<codex_home>/sessions/YYYY/MM/DD/*.jsonl{,.zst}`.
pub fn read_home_session_limits(codex_home: &Path, now_ms: i64) -> Vec<AccountQuotaView> {
    let sessions_root = codex_home.join("sessions");
    if !sessions_root.is_dir() {
        return Vec::new();
    }
    let mut seen_workspaces = HashSet::new();
    let mut out = Vec::new();
    for path in newest_session_logs(&sessions_root) {
        let Some(rec) = extract_log_record(&path) else {
            continue;
        };
        if !seen_workspaces.insert(rec.workspace.clone()) {
            continue;
        }
        let bucket = normalize_session_rate_limits(&rec.limits);
        let limits_payload = json!({
            "accountId": rec.workspace,
            "rateLimits": bucket,
            "rateLimitResetCredits": rec.limits.get("rate_limit_reset_credits")
                .or_else(|| rec.limits.get("rateLimitResetCredits"))
                .cloned().unwrap_or(Value::Null),
        });
        let account_payload = json!({
            "planType": rec.limits["plan_type"],
        });
        let fallback_label = codex_client_display(rec.client_surface.as_deref());
        if let Some(mut view) = parse_rate_limits_to_view(
            &limits_payload,
            &account_payload,
            None,
            Some(&fallback_label),
            codex_home,
            rec.observed_at_ms.unwrap_or(now_ms),
        ) {
            view.note = None;
            out.push(view);
        }
    }
    out
}

fn newest_session_logs(sessions_root: &Path) -> Vec<PathBuf> {
    let mut logs: Vec<(i64, PathBuf)> = recent_day_dirs(sessions_root, MAX_DAYS)
        .into_iter()
        .flat_map(|day| fs::read_dir(day).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter(|path| !rollout_segment(path).is_empty() && path.is_file())
        .map(|path| (file_mtime_ms(&path), path))
        .collect();
    logs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    logs.into_iter().take(MAX_LOGS).map(|(_, p)| p).collect()
}

struct SessionLimitRecord {
    workspace: String,
    client_surface: Option<String>,
    observed_at_ms: Option<i64>,
    limits: Value,
}

fn extract_log_record(path: &Path) -> Option<SessionLimitRecord> {
    let (head, tail) = read_head_and_tail(path)?;
    let first_line = head.lines().next()?;
    let meta: Value = serde_json::from_str(first_line).ok()?;
    if meta["type"] != "session_meta" {
        return None;
    }
    let payload = &meta["payload"];
    let workspace = payload["creator_account_id"]
        .as_str()
        .filter(|s| !s.is_empty())?
        .to_owned();
    let client_surface = codex_client_surface(
        payload["source"].as_str(),
        payload["originator"].as_str(),
    );

    tail.lines().rev().find_map(|line| {
        if !line.contains("\"token_count\"") || !line.contains("\"rate_limits\"") {
            return None;
        }
        let event: Value = serde_json::from_str(line).ok()?;
        if event["payload"]["type"] != "token_count" {
            return None;
        }
        let limits = &event["payload"]["rate_limits"];
        if !limits["primary"].is_object() && !limits["secondary"].is_object() {
            return None;
        }
        let observed_at_ms = event["timestamp"].as_str().and_then(parse_rfc3339_ms);
        Some(SessionLimitRecord {
            workspace: workspace.clone(),
            client_surface: client_surface.clone(),
            observed_at_ms,
            limits: limits.clone(),
        })
    })
}

fn read_head_and_tail(path: &Path) -> Option<(String, String)> {
    if is_zstd_rollout(path) {
        let text = read_zstd_to_string(path, 8 * 1024 * 1024).ok()?;
        return Some((text.clone(), text));
    }
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len() as usize;
    let mut head_buf = vec![0u8; len.min(HEAD_BYTES)];
    file.read_exact(&mut head_buf).ok()?;
    let head = String::from_utf8_lossy(&head_buf).into_owned();

    let tail = if len <= TAIL_BYTES {
        if len <= HEAD_BYTES {
            head.clone()
        } else {
            file.seek(SeekFrom::Start(0)).ok()?;
            let mut all = vec![0u8; len];
            file.read_exact(&mut all).ok()?;
            String::from_utf8_lossy(&all).into_owned()
        }
    } else {
        file.seek(SeekFrom::Start((len - TAIL_BYTES) as u64)).ok()?;
        let mut tail_buf = vec![0u8; TAIL_BYTES];
        file.read_exact(&mut tail_buf).ok()?;
        let raw = String::from_utf8_lossy(&tail_buf);
        raw.split_once('\n')
            .map(|(_, rest)| rest.to_owned())
            .unwrap_or_else(|| raw.into_owned())
    };
    Some((head, tail))
}

fn normalize_session_rate_limits(limits: &Value) -> Value {
    let convert_win = |w: &Value| -> Value {
        if !w.is_object() {
            return Value::Null;
        }
        json!({
            "usedPercent": w["used_percent"],
            "windowDurationMins": w["window_minutes"],
            "resetsAt": w["resets_at"],
        })
    };
    json!({
        "limitId": limits["limit_id"].as_str().unwrap_or("codex"),
        "limitName": limits["limit_name"],
        "primary": convert_win(&limits["primary"]),
        "secondary": convert_win(&limits["secondary"]),
        "planType": limits["plan_type"],
    })
}

/// Converts a Codex `account/rateLimits/read` (or normalized session-log)
/// payload + `account/read` payload into a canonical `AccountQuotaView`.
pub fn parse_rate_limits_to_view(
    limits: &Value,
    account: &Value,
    completed_email: Option<&str>,
    fallback_label: Option<&str>,
    codex_home: &Path,
    updated_at_ms: i64,
) -> Option<AccountQuotaView> {
    let workspace = limits["accountId"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let email = account["email"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| completed_email.map(str::trim).filter(|s| !s.is_empty()));

    let mut buckets: Vec<(String, &Value)> = match limits["rateLimitsByLimitId"].as_object() {
        Some(map) => map.iter().map(|(k, v)| (k.clone(), v)).collect(),
        None => limits["rateLimits"]
            .is_object()
            .then(|| &limits["rateLimits"])
            .map(|v| (v["limitId"].as_str().unwrap_or("codex").to_owned(), v))
            .into_iter()
            .collect(),
    };
    buckets.sort_by(|a, b| match (a.0.as_str(), b.0.as_str()) {
        ("codex", "codex") => std::cmp::Ordering::Equal,
        ("codex", _) => std::cmp::Ordering::Less,
        (_, "codex") => std::cmp::Ordering::Greater,
        _ => a.0.cmp(&b.0),
    });

    let plan = buckets
        .iter()
        .find_map(|(_, b)| b["planType"].as_str())
        .or_else(|| account["planType"].as_str())
        .map(str::to_owned);

    let mut windows = Vec::new();
    let mut rate_limited = false;
    for (bucket_id, bucket) in &buckets {
        let service = bucket["limitName"].as_str().unwrap_or(bucket_id);
        for slot in ["primary", "secondary"] {
            let win = &bucket[slot];
            let Some(used_pct) = win["usedPercent"].as_f64().filter(|v| v.is_finite()) else {
                continue;
            };
            let clamped = used_pct.clamp(0.0, 100.0);
            if clamped >= 100.0 {
                rate_limited = true;
            }
            let mins = win["windowDurationMins"].as_f64().filter(|v| *v > 0.0);
            let label = format_window_label(bucket_id, service, mins, slot == "secondary");
            let resets_at_ms = parse_reset_timestamp_ms(&win["resetsAt"]);
            windows.push(QuotaWindow {
                label,
                used_pct: Some(clamped),
                remaining_pct: Some((100.0 - clamped).clamp(0.0, 100.0)),
                used: None,
                limit: None,
                unit: Some("%".to_string()),
                resets_at_ms,
            });
        }
    }

    if windows.is_empty() {
        return None;
    }

    let id = canonical_codex_account_id(workspace, email, codex_home);
    let account_label = email
        .map(str::to_owned)
        .or_else(|| fallback_label.map(str::to_owned))
        .or_else(|| workspace.map(|ws| format!("workspace:{ws}")));

    Some(AccountQuotaView {
        id,
        agent: AgentKind::Codex,
        provider: "openai".to_string(),
        account_label,
        plan,
        status: if rate_limited {
            QuotaStatus::RateLimited
        } else {
            QuotaStatus::Ok
        },
        windows,
        balance: None,
        balance_currency: None,
        note: None,
        updated_at_ms, reset_credits: super::account::parse_reset_credits(limits),
    })
}

/// Builds a canonical account ID so `app-server` and session-log readings for
/// the same workspace/email merge cleanly into a single `AccountQuotaView`.
pub fn canonical_codex_account_id(
    workspace: Option<&str>,
    email: Option<&str>,
    codex_home: &Path,
) -> String {
    if let Some(ws) = workspace.filter(|s| !s.is_empty()) {
        return format!("codex:ws:{ws}");
    }
    if let Some(em) = email.filter(|s| !s.is_empty()) {
        return format!("codex:email:{}", em.to_ascii_lowercase());
    }
    format!("codex:home:{}", codex_home.to_string_lossy())
}

fn format_window_label(
    bucket_id: &str,
    service: &str,
    mins: Option<f64>,
    secondary: bool,
) -> String {
    let period = match mins.map(|m| m.round() as u64) {
        Some(270..=330) => "5h".to_string(),
        Some(1380..=1500) => "24h".to_string(),
        Some(9900..=10260) => "Weekly".to_string(),
        Some(m) if m >= 1440 && m % 1440 == 0 => format!("{}d", m / 1440),
        Some(m) if m >= 60 && m % 60 == 0 => format!("{}h", m / 60),
        Some(m) => format!("{m}m"),
        None => if secondary { "Weekly" } else { "5h" }.to_string(),
    };
    if bucket_id == "codex" {
        period
    } else {
        format!("{service} · {period}")
    }
}

fn parse_reset_timestamp_ms(val: &Value) -> Option<i64> {
    if let Some(n) = val.as_f64().filter(|n| n.is_finite() && *n > 0.0) {
        return Some(if n >= 1e12 { n as i64 } else { (n * 1000.0) as i64 });
    }
    val.as_str().and_then(parse_rfc3339_ms)
}
