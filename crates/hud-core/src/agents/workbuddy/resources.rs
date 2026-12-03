//! CodeBuddy / CodeBuddy CN personal & enterprise resource meter parsers.
use super::summary::{amount, make_credit_window, parse_cst_end, round2, REWARD_PACKAGES};
use crate::agents::types::{AccountQuotaView, QuotaStatus};
use crate::protocol::AgentKind;
use chrono::{DateTime, Utc};
use serde_json::Value;

/// Parses CodeBuddy / CodeBuddy CN `/v2/billing/meter/get-user-resource` `data` object.
pub fn parse_codebuddy_resources(
    agent: AgentKind,
    data: &Value,
    account_label: Option<String>,
    now: DateTime<Utc>,
) -> Result<AccountQuotaView, String> {
    let accounts = data
        .pointer("/Response/Data/Accounts")
        .or_else(|| data.get("Accounts"))
        .or_else(|| data.get("list"))
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{} credit usage has an unsupported format.", agent.label()))?;

    let (mut total, mut left, mut plan_name, mut earliest) =
        (0.0, 0.0, None::<String>, None::<DateTime<Utc>>);
    for item in accounts {
        let code = item["PackageCode"].as_str().unwrap_or_default();
        if code == "TCACA_code_009_0XmEQc2xOf" {
            continue;
        }
        let Some(cap) = item_amount(
            item,
            &[
                "CycleCapacitySizePrecise",
                "CycleCapacitySize",
                "CapacitySize",
                "CycleTotalCapacity",
            ],
        ) else {
            continue;
        };
        let rem = item_amount(
            item,
            &[
                "CycleCapacityRemainPrecise",
                "CycleCapacityRemain",
                "CapacityRemain",
                "CycleRemainCapacity",
            ],
        )
        .unwrap_or_else(|| {
            let used = item_amount(
                item,
                &[
                    "CycleCapacityUsedPrecise",
                    "CycleCapacityUsed",
                    "CapacityUsed",
                ],
            )
            .unwrap_or(0.0);
            (cap - used).max(0.0)
        });
        total += cap;
        left += rem.min(cap);
        if plan_name.is_none() && !REWARD_PACKAGES.contains(&code) {
            plan_name = item["PackageName"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
        }
        if !REWARD_PACKAGES.contains(&code) {
            if let Some(end_str) = item["CycleEndTime"]
                .as_str()
                .or_else(|| item["PackageEndTime"].as_str())
            {
                if let Some(end) = parse_cst_end(end_str, now) {
                    earliest = Some(earliest.map_or(end, |prev| prev.min(end)));
                }
            }
        }
    }

    let mut windows = Vec::new();
    let mut note = None;
    let balance = if total > 0.0 {
        let cap = round2(total);
        let rem = round2(left);
        windows.push(make_credit_window(
            "Credits",
            cap,
            rem,
            earliest.map(|t| t.timestamp_millis()),
        ));
        Some(rem)
    } else {
        note = Some(format!(
            "{} reports no credit allowance for this account.",
            agent.label()
        ));
        None
    };

    Ok(AccountQuotaView {
        id: format!("{}:account", agent.cli_arg()),
        agent,
        provider: agent.cli_arg().to_owned(),
        account_label,
        plan: plan_name,
        status: QuotaStatus::Ok,
        windows,
        balance,
        balance_currency: Some("credits".to_owned()),
        note,
        updated_at_ms: now.timestamp_millis(), reset_credits: None,
    })
}

/// Parses `/v2/billing/meter/get-enterprise-user-usage` `data` object.
pub fn parse_enterprise_usage(
    agent: AgentKind,
    data: &Value,
    account_label: Option<String>,
    now: DateTime<Utc>,
) -> Option<AccountQuotaView> {
    let inner = data
        .get("Response")
        .and_then(|r| r.get("Data"))
        .or_else(|| data.get("data"))
        .unwrap_or(data);
    let limit = signed_amount(inner.get("limit_num").or_else(|| inner.get("limitNum")))?;
    let used = signed_amount(
        inner
            .get("used_num")
            .or_else(|| inner.get("usedNum"))
            .or_else(|| inner.get("credit")),
    )
    .unwrap_or(0.0)
    .max(0.0);
    let reset_ms = inner
        .get("cycle_end_time")
        .or_else(|| inner.get("cycleEndTime"))
        .or_else(|| inner.get("cycle_reset_time"))
        .or_else(|| inner.get("cycleResetTime"))
        .and_then(Value::as_str)
        .and_then(|s| parse_cst_end(s, now))
        .map(|dt| dt.timestamp_millis());

    let mut windows = Vec::new();
    let balance = if limit > 0.0 {
        let cap = round2(limit);
        let rem = round2((limit - used).max(0.0));
        windows.push(make_credit_window("Enterprise credits", cap, rem, reset_ms));
        Some(rem)
    } else {
        None
    };

    Some(AccountQuotaView {
        id: format!("{}:account", agent.cli_arg()),
        agent,
        provider: agent.cli_arg().to_owned(),
        account_label,
        plan: Some("Enterprise".to_owned()),
        status: QuotaStatus::Ok,
        windows,
        balance,
        balance_currency: Some("credits".to_owned()),
        note: None,
        updated_at_ms: now.timestamp_millis(), reset_credits: None,
    })
}

fn item_amount(item: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| amount(&item[*k]))
}

fn signed_amount(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|n| n.is_finite())
}
