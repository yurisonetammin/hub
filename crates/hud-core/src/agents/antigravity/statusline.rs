//! Tier 2: Official Antigravity CLI (`agy`) status-line report sanitization,
//! disk discovery, and quota parsing.
use super::gemini_roots;
use super::quotas::{antigravity_account_id, status_from_windows, window_from_fraction};
use crate::agents::common::parse_rfc3339_ms;
use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext};
use crate::protocol::AgentKind;
use chrono::DateTime;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::path::Path;

/// A status-line report older than 5 minutes is considered stale.
pub const STALE_AFTER_SECONDS: i64 = 300;
const MAX_REPORT_BYTES: u64 = 64 * 1024;

/// Parsed status-line account plus freshness metadata for merge resolution.
#[derive(Debug, Clone)]
pub struct StatuslineAccount {
    pub view: AccountQuotaView,
    pub email_lower: String,
    pub observed_at_ms: i64,
    pub is_stale: bool,
}

/// Strips private conversation, workspace, and transcript fields from an official
/// `agy` status-line stdin payload, preserving only validated account & quota facts.
pub fn sanitize(payload: &Value, observed_at: &str) -> Option<Value> {
    let observed = DateTime::parse_from_rfc3339(observed_at.trim()).ok()?;
    let email = payload["email"].as_str()?.trim().to_ascii_lowercase();
    if email.is_empty() || email.chars().any(char::is_control) {
        return None;
    }
    let mut quota = Map::new();
    for (id, bucket) in payload["quota"].as_object()? {
        if id.trim().is_empty() || id.chars().any(char::is_control) {
            continue;
        }
        let Some(fraction) = bucket["remaining_fraction"]
            .as_f64()
            .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
        else {
            continue;
        };
        let reset = bucket["reset_time"]
            .as_str()
            .and_then(|v| DateTime::parse_from_rfc3339(v.trim()).ok())
            .map(|dt| dt.to_rfc3339());
        quota.insert(
            id.clone(),
            json!({ "remaining_fraction": fraction, "reset_time": reset }),
        );
    }
    Some(json!({
        "observedAt": observed.to_rfc3339(),
        "email": email,
        "plan_tier": payload["plan_tier"].as_str().map(str::trim).filter(|v| !v.is_empty()),
        "quota": quota,
    }))
}

/// Parses a sanitized (or raw) status-line report into a `StatuslineAccount`.
pub fn parse_report(report: &Value, now_ms: i64) -> Option<StatuslineAccount> {
    let observed_raw = report["observedAt"]
        .as_str()
        .or_else(|| report["observed_at"].as_str())?;
    let clean = sanitize(report, observed_raw)?;
    let email = clean["email"].as_str()?.to_owned();
    let observed_at_ms = parse_rfc3339_ms(clean["observedAt"].as_str()?)?;
    let stale_by_age = (now_ms - observed_at_ms) > STALE_AFTER_SECONDS * 1000;

    let mut groups = BTreeSet::new();
    let mut raw_windows: Vec<(&str, Option<&str>, f64, Option<i64>, bool)> = Vec::new();
    for (key, bucket) in clean["quota"].as_object()? {
        let Some(fraction) = bucket["remaining_fraction"].as_f64() else {
            continue;
        };
        let (group, period, known_family) = match key.as_str() {
            "gemini-weekly" => ("Gemini", Some("7d"), true),
            "gemini-5h" => ("Gemini", Some("5h"), true),
            "3p-weekly" => ("3rd-party", Some("7d"), true),
            "3p-5h" => ("3rd-party", Some("5h"), true),
            _ => (key.as_str(), None, false),
        };
        groups.insert(group);
        let reset_ms = bucket["reset_time"].as_str().and_then(parse_rfc3339_ms);
        raw_windows.push((group, period, fraction, reset_ms, known_family));
    }

    let single_known_group = groups.len() == 1;
    let mut any_expired = false;
    let windows: Vec<QuotaWindow> = raw_windows
        .into_iter()
        .map(|(group, period, fraction, reset_ms, known_family)| {
            if reset_ms.is_some_and(|r| r <= now_ms) {
                any_expired = true;
            }
            let label = match (single_known_group && known_family, period) {
                (true, Some("7d")) => "Weekly".to_string(),
                (true, Some("5h")) => "5h".to_string(),
                (_, Some(p)) => format!("{group} {p}"),
                (_, None) => group.to_string(),
            };
            window_from_fraction(label, fraction, reset_ms)
        })
        .collect();

    let is_stale = stale_by_age || (!windows.is_empty() && any_expired);
    let plan = clean["plan_tier"].as_str().map(str::to_owned);
    let mut status = status_from_windows(&windows);
    let note = if windows.is_empty() {
        Some("Antigravity CLI identified the account but reports no quota percentage.".to_string())
    } else if is_stale {
        if status == QuotaStatus::Ok {
            status = QuotaStatus::Unavailable;
        }
        Some("Cached Antigravity CLI status-line report is stale.".to_string())
    } else {
        None
    };

    let view = AccountQuotaView {
        id: antigravity_account_id(&[&email, ""]),
        agent: AgentKind::Antigravity,
        provider: "antigravity_cli".to_string(),
        account_label: Some(email.clone()),
        plan,
        status,
        windows,
        balance: None,
        balance_currency: None,
        note,
        updated_at_ms: observed_at_ms, reset_credits: None,
    };

    Some(StatuslineAccount {
        view,
        email_lower: email,
        observed_at_ms,
        is_stale,
    })
}

/// Discovers cached Antigravity CLI status-line JSON reports on disk.
pub fn discover_reports(ctx: &ScanContext) -> Vec<Value> {
    let mut reports = Vec::new();
    for root in gemini_roots(ctx) {
        let cli_dir = root.join("antigravity-cli");
        for name in ["statusline.json", "statusline_report.json", "status-line.json"] {
            if let Some(val) = read_json_file_bounded(&cli_dir.join(name)) {
                reports.push(val);
            }
        }
    }

    let mut report_dirs = Vec::new();
    if let Some(ref local) = ctx.local_appdata {
        report_dirs.push(local.join("agent-hud").join("reports").join("antigravity"));
    }
    if let Some(ref roaming) = ctx.appdata {
        report_dirs.push(roaming.join("agent-hud").join("reports").join("antigravity"));
    }
    for home in &ctx.homes {
        report_dirs.push(home.join(".agent-hud").join("reports").join("antigravity"));
    }

    for dir in report_dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json") {
                if let Some(val) = read_json_file_bounded(&path) {
                    reports.push(val);
                }
            }
        }
    }
    reports
}

fn read_json_file_bounded(path: &Path) -> Option<Value> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_REPORT_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice::<Value>(&bytes).ok()
}
