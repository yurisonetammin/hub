//! Parses Antigravity loopback RPC responses (`GetUserStatus` and
//! `RetrieveUserQuotaSummary`) into `AccountQuotaView` and `QuotaWindow`.
use crate::agents::common::parse_rfc3339_ms;
use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow};
use crate::protocol::AgentKind;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Computes a deterministic short SHA-256 account ID for Antigravity accounts.
pub fn antigravity_account_id(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"antigravity:");
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update(b"\0");
    }
    let hex = format!("{:x}", hasher.finalize());
    format!("antigravity:{}", &hex[..16])
}

/// Short label for an Antigravity model family group (matching agenthub).
pub fn group_word(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("claude") || lower.contains("gpt") {
        return "3rd-party".into();
    }
    name.split_whitespace()
        .next()
        .filter(|w| !w.is_empty())
        .unwrap_or(name)
        .to_owned()
}

/// Builds a `QuotaWindow` from a remaining fraction in `0.0..=1.0`.
pub fn window_from_fraction(
    label: String,
    remaining_fraction: f64,
    resets_at_ms: Option<i64>,
) -> QuotaWindow {
    let clamped = remaining_fraction.clamp(0.0, 1.0);
    let remaining_pct = (clamped * 10000.0).round() / 100.0;
    let used_pct = ((1.0 - clamped) * 10000.0).round() / 100.0;
    QuotaWindow {
        label,
        used_pct: Some(used_pct),
        remaining_pct: Some(remaining_pct),
        used: None,
        limit: None,
        unit: Some("%".to_string()),
        resets_at_ms,
    }
}

/// Derives `QuotaStatus` from parsed quota windows.
pub fn status_from_windows(windows: &[QuotaWindow]) -> QuotaStatus {
    if windows.is_empty() {
        return QuotaStatus::Unavailable;
    }
    if windows
        .iter()
        .any(|w| w.remaining_pct.is_some_and(|r| r <= 0.0) || w.used_pct.is_some_and(|u| u >= 100.0))
    {
        return QuotaStatus::RateLimited;
    }
    QuotaStatus::Ok
}

/// Parses `RetrieveUserQuotaSummary` response into exact 5h/7d quota windows.
pub fn parse_summary_windows(summary: &Value) -> Option<Vec<QuotaWindow>> {
    let groups = summary["response"]["groups"]
        .as_array()
        .or_else(|| summary["groups"].as_array())?;
    let mut seen_ids = BTreeSet::new();
    let mut active_groups = BTreeSet::new();
    let mut parsed: Vec<(String, Option<&str>, f64, Option<i64>)> = Vec::new();

    for (index, group) in groups.iter().enumerate() {
        let buckets = group["buckets"].as_array()?;
        let group_name = group["displayName"]
            .as_str()
            .or_else(|| group["name"].as_str())
            .unwrap_or("");
        for bucket in buckets {
            let key = bucket["bucketId"]
                .as_str()
                .or_else(|| bucket["id"].as_str())
                .filter(|id| !id.is_empty())?;
            if !seen_ids.insert(key) {
                return None;
            }
            let Some(fraction) = bucket["remainingFraction"]
                .as_f64()
                .or_else(|| bucket["remaining_fraction"].as_f64())
                .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
            else {
                continue;
            };
            active_groups.insert(index);
            let reset_ms = bucket["resetTime"]
                .as_str()
                .or_else(|| bucket["reset_time"].as_str())
                .and_then(parse_rfc3339_ms);
            let window_kind = bucket["window"].as_str();
            let word = if group_name.is_empty() {
                bucket["displayName"]
                    .as_str()
                    .or_else(|| bucket["name"].as_str())
                    .unwrap_or(key)
                    .to_owned()
            } else {
                group_word(group_name)
            };
            parsed.push((word, window_kind, fraction, reset_ms));
        }
    }

    if parsed.is_empty() {
        return None;
    }
    let single_group = active_groups.len() == 1;
    let windows = parsed
        .into_iter()
        .map(|(word, window_kind, fraction, reset_ms)| {
            let label = match (single_group, window_kind) {
                (true, Some("weekly")) => "Weekly".to_string(),
                (true, Some("5h")) => "5h".to_string(),
                (false, Some("weekly")) => format!("{word} 7d"),
                (false, Some("5h")) => format!("{word} 5h"),
                _ => word,
            };
            window_from_fraction(label, fraction, reset_ms)
        })
        .collect();
    Some(windows)
}

/// Parses `GetUserStatus` + optional `RetrieveUserQuotaSummary` into an `AccountQuotaView`.
pub fn parse_service_account(
    scope: &str,
    body: &Value,
    summary: Option<&Value>,
    now_ms: i64,
) -> Result<AccountQuotaView, String> {
    let user = &body["userStatus"];
    let configs = user["cascadeModelConfigData"]["clientModelConfigs"]
        .as_array()
        .ok_or_else(|| "Antigravity local service returned an unsupported quota format.".to_string())?;

    let email = user["email"]
        .as_str()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let team_id = user["teamId"].as_str().map(str::trim).unwrap_or("");
    let lower_email = email.map(str::to_ascii_lowercase);
    let id = match lower_email.as_deref() {
        Some(em) => antigravity_account_id(&[em, team_id]),
        None => antigravity_account_id(&[scope]),
    };

    let plan = user["userTier"]["name"]
        .as_str()
        .or_else(|| user["planStatus"]["planInfo"]["planName"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let windows = summary
        .and_then(parse_summary_windows)
        .unwrap_or_else(|| parse_legacy_configs(configs));

    let status = status_from_windows(&windows);
    let note = windows
        .is_empty()
        .then(|| "Antigravity is connected; local service reports no quota percentage.".to_string());

    Ok(AccountQuotaView {
        id,
        agent: AgentKind::Antigravity,
        provider: "antigravity".to_string(),
        account_label: email.map(str::to_owned),
        plan,
        status,
        windows,
        balance: None,
        balance_currency: None,
        note,
        updated_at_ms: now_ms, reset_credits: None,
    })
}

fn parse_legacy_configs(configs: &[Value]) -> Vec<QuotaWindow> {
    // Keyed by model family; keeps the most-used (lowest remaining) bucket per family.
    let mut pools: BTreeMap<String, (String, f64, Option<i64>)> = BTreeMap::new();
    for config in configs {
        let Some(fraction) = config["quotaInfo"]["remainingFraction"]
            .as_f64()
            .filter(|f| f.is_finite() && (0.0..=1.0).contains(f))
        else {
            continue;
        };
        let model = config["modelOrAlias"]["model"].as_str().unwrap_or("");
        let label = config["label"].as_str().unwrap_or(model);
        let lower = format!("{model} {label}").to_ascii_lowercase();
        if ["lite", "autocomplete", "image"]
            .iter()
            .any(|word| lower.contains(word))
        {
            continue;
        }
        let (family, short_label) = if lower.contains("gemini") {
            ("gemini".to_string(), "Gemini".to_string())
        } else if lower.contains("claude") || lower.contains("gpt") {
            ("claude-gpt".to_string(), "3rd-party".to_string())
        } else if !model.is_empty() {
            (model.to_string(), group_word(label))
        } else {
            continue;
        };
        let used = (1.0 - fraction) * 100.0;
        if pools
            .get(&family)
            .is_some_and(|(_, existing_frac, _)| ((1.0 - *existing_frac) * 100.0) >= used)
        {
            continue;
        }
        let reset_ms = config["quotaInfo"]["resetTime"]
            .as_str()
            .and_then(parse_rfc3339_ms);
        pools.insert(family, (short_label, fraction, reset_ms));
    }

    pools
        .into_values()
        .map(|(label, fraction, reset_ms)| window_from_fraction(label, fraction, reset_ms))
        .collect()
}
