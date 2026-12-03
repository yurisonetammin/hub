//! Live weekly quota reader for Grok Bot via Cursor's DashboardService (`GetSandUsageStatus`),
//! matching upstream `agenthub/src/crates/agents/src/grok/weekly.rs`.
use crate::agents::common::parse_rfc3339_ms;
use crate::agents::cursor::account::read_local_sign_in;
use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext};
use crate::protocol::AgentKind;
use reqwest::blocking::Client;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;

const DASHBOARD_BASE: &str = "https://api2.cursor.sh/aiserver.v1.DashboardService";
const NO_CEILING_CENTS: f64 = 2_147_483_647.0;

/// Fetches Grok Bot's live weekly quota using Cursor's decrypted token when both share an account.
pub fn poll_live(ctx: &ScanContext, slot: &str) -> Option<AccountQuotaView> {
    let cursor = read_local_sign_in(ctx)?;
    if slot.rsplit('|').next() != Some(cursor.user.as_str()) {
        return None;
    }
    let client = Client::builder().timeout(Duration::from_secs(10)).build().ok()?;
    let status = post_dashboard(&client, &cursor.token, "GetSandUsageStatus")?;
    let period = post_dashboard(&client, &cursor.token, "GetCurrentPeriodUsage");
    parse_sand_usage_status(&status, period.as_ref(), slot, cursor.email, ctx.now_ms)
}

fn post_dashboard(client: &Client, token: &str, method: &str) -> Option<Value> {
    let resp = client
        .post(format!("{DASHBOARD_BASE}/{method}"))
        .header("Authorization", format!("Bearer {token}"))
        .header("Connect-Protocol-Version", "1")
        .json(&json!({}))
        .send()
        .ok()?;
    resp.status().is_success().then(|| resp.json::<Value>().ok()).flatten()
}

/// Parses `GetSandUsageStatus` (+ optional `GetCurrentPeriodUsage`) into an `AccountQuotaView`.
pub(crate) fn parse_sand_usage_status(
    status: &Value,
    period: Option<&Value>,
    slot: &str,
    email: Option<String>,
    now_ms: i64,
) -> Option<AccountQuotaView> {
    if !status.is_object() || status["usesPooledEnterpriseAllowance"] == true {
        return None;
    }
    let pct = status["usagePercent"]
        .as_f64()
        .filter(|n| n.is_finite() && *n >= 0.0)?
        .clamp(0.0, 100.0);
    let included = status["hasNonZeroIncludedLimit"] == true;
    let trial = status["sandTrialExpiresAt"]
        .as_str()
        .and_then(parse_rfc3339_ms)
        .is_some_and(|at| at > now_ms);
    if status["isTeamSeat"] == true || (!included && !trial) {
        return None;
    }
    let reset_ms = status["nextResetTimestampUtc"]
        .as_str()
        .and_then(parse_rfc3339_ms)
        .filter(|at| *at > 0);
    let mut windows = vec![QuotaWindow {
        label: if trial { "Trial usage limit" } else { "Weekly usage limit" }.to_string(),
        used_pct: Some(pct),
        remaining_pct: Some((100.0 - pct).max(0.0)),
        used: None,
        limit: None,
        unit: Some("%".to_string()),
        resets_at_ms: reset_ms,
    }];
    if included {
        if let Some(spend) = period.map(|p| &p["spendLimitUsage"]).filter(|s| s.is_object()) {
            if let Some(cap) = spend["individualLimit"]
                .as_f64()
                .filter(|n| n.is_finite() && *n > 0.0 && *n < NO_CEILING_CENTS)
            {
                let used_c = spend["individualUsed"].as_f64().unwrap_or(0.0).max(0.0);
                let epct = (used_c / cap * 100.0).clamp(0.0, 100.0);
                windows.push(QuotaWindow {
                    label: "Extra usage".to_string(),
                    used_pct: Some(epct),
                    remaining_pct: Some((100.0 - epct).max(0.0)),
                    used: Some(used_c / 100.0),
                    limit: Some(cap / 100.0),
                    unit: Some("USD".to_string()),
                    resets_at_ms: reset_ms,
                });
            }
        }
    }
    let merged_plan = (status["isUnified"] == true)
        .then(|| status["cursorPlanName"].as_str().map(str::trim))
        .flatten()
        .filter(|s| !s.is_empty());
    let plan = merged_plan
        .or_else(|| status["grokPlanLabel"].as_str().filter(|p| !p.is_empty() && *p != "Grok Bot Plan"))
        .map(str::to_string);
    let slot_hash = format!("{:x}", Sha256::digest(slot.as_bytes()))[..12].to_string();
    Some(AccountQuotaView {
        id: format!("grok_bot:{slot_hash}"),
        agent: AgentKind::GrokBot,
        provider: "xAI Grok".to_string(),
        account_label: email.or_else(|| plan.clone()),
        plan,
        status: if pct >= 100.0 { QuotaStatus::RateLimited } else { QuotaStatus::Ok },
        windows,
        balance: None,
        balance_currency: None,
        note: None,
        updated_at_ms: now_ms,
        reset_credits: None,
    })
}
