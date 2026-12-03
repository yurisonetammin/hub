//! WorkBuddy summary & package cycle-end JSON parser.
use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow};
use crate::protocol::AgentKind;
use chrono::{DateTime, FixedOffset, NaiveDateTime, Utc};
use serde_json::Value;

pub const PAID_PACKAGES: &[&str] = &[
    "TCACA_code_002_AkiJS3ZHF5",
    "TCACA_code_005_maRGyrHhw1",
    "TCACA_code_003_FAnt7lcmRT",
    "TCACA_code_023_4xbGhMrE6q",
    "TCACA_code_026_BaESVICNoi",
    "TCACA_code_027_0FCGVA6vSa",
    "TCACA_code_043_6oIkxT7Z0S",
    "TCACA_code_009_0XmEQc2xOf",
    "TCACA_code_038_OhvqZtiPKr",
    "TCACA_code_036_lupO5WgNdG",
];

pub const FREE_PACKAGES: &[&str] = &[
    "TCACA_code_001_PqouKr6QWV",
    "TCACA_code_008_cfWoLwvjU4",
    "TCACA_code_035_ArVxJcGDsm",
    "TCACA_code_006_DbXS0lrypC",
    "TCACA_code_039_KRcQj7wUat",
    "TCACA_code_040_mi9rCYg46x",
    "TCACA_code_007_nzdH5h4Nl0",
    "TCACA_code_028_NtpWi0jzXs",
    "TCACA_code_037_WxOD3MpI2o",
    "TCACA_code_029_6wCGEWquYy",
    "TCACA_code_030_BjSt89qTvr",
];

pub const REWARD_PACKAGES: &[&str] = &[
    "TCACA_code_007_nzdH5h4Nl0",
    "TCACA_code_029_6wCGEWquYy",
    "TCACA_code_030_BjSt89qTvr",
];

/// Parses WorkBuddy's `/billing/meter/get-user-resource-summary` `data` object.
pub fn parse_workbuddy_summary(
    summary: &Value,
    account_label: Option<String>,
    reset_ms: Option<i64>,
    now_ms: i64,
) -> Result<AccountQuotaView, String> {
    let has_groups = summary["CreditGroups"].is_array();
    let has_total = amount(&summary["TotalCredits"]).is_some();
    let packages = match summary["Packages"].as_array() {
        Some(arr) => arr.as_slice(),
        None if has_groups || has_total => &[],
        None => return Err("WorkBuddy credit usage has an unsupported format.".to_string()),
    };
    let (mut pkg_total, mut pkg_left) = (0.0, 0.0);
    for package in packages
        .iter()
        .filter(|p| p["CapacityUnit"] == "credits" && !is_reward(p))
    {
        pkg_total += amount(&package["CycleTotalCapacity"])
            .ok_or_else(|| "WorkBuddy package capacity has an unsupported format.".to_string())?;
        pkg_left += amount(&package["CycleRemainCapacity"])
            .ok_or_else(|| "WorkBuddy package remaining has an unsupported format.".to_string())?;
    }

    let (mut group_total, mut group_left, mut reward_total, mut reward_left) = (0.0, 0.0, 0.0, 0.0);
    for group in summary["CreditGroups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|g| g["CapacityUnit"] == "credits")
    {
        if let (Some(t), Some(l)) = (
            amount(&group["CycleTotalCapacity"]),
            amount(&group["CycleRemainCapacity"]),
        ) {
            if group["Kind"] == "benefit" {
                reward_total += t;
                reward_left += l;
            } else {
                group_total += t;
                group_left += l;
            }
        }
    }

    let (plan_total, plan_left) = if group_total > 0.0 {
        (round2(group_total), round2(group_left))
    } else {
        (round2(pkg_total), round2(pkg_left))
    };
    let reward_total = round2(reward_total);
    let reward_left = round2(reward_left);
    let available = amount(&summary["TotalCredits"])
        .map(round2)
        .unwrap_or_else(|| round2(plan_left + reward_left));

    let mut windows = Vec::new();
    if plan_total > 0.0 {
        windows.push(make_credit_window(
            "Plan credits",
            plan_total,
            plan_left,
            reset_ms,
        ));
    }
    if reward_total > 0.0 {
        windows.push(make_credit_window(
            "Bonus credits",
            reward_total,
            reward_left,
            None,
        ));
    }

    let plan = summary["SubscriptionPackageName"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let note = if windows.is_empty() && available <= 0.0 {
        Some("WorkBuddy reports no credit allowance for this account.".to_owned())
    } else if reward_total > 0.0 && plan_total > 0.0 {
        Some(format!(
            "Plan {plan_left:.0}/{plan_total:.0} · Bonus {reward_left:.0} credits"
        ))
    } else {
        None
    };

    Ok(AccountQuotaView {
        id: "workbuddy:account".to_owned(),
        agent: AgentKind::WorkBuddy,
        provider: "workbuddy".to_owned(),
        account_label,
        plan,
        status: QuotaStatus::Ok,
        windows,
        balance: (plan_total > 0.0 || reward_total > 0.0 || available > 0.0).then_some(available),
        balance_currency: Some("credits".to_owned()),
        note,
        updated_at_ms: now_ms, reset_credits: None,
    })
}

pub fn earliest_cycle_end(page: &Value, free: bool, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    page["Accounts"]
        .as_array()?
        .iter()
        .filter(|account| account["CapacityUnit"] == "credits")
        .filter(|account| !free || !is_reward(account))
        .filter_map(|account| parse_cst_end(account["CycleEndTime"].as_str()?, now))
        .min()
}

pub fn parse_cst_end(text: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let china = FixedOffset::east_opt(8 * 3600)?;
    let end = NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M:%S").ok()?;
    let end =
        end.and_local_timezone(china).single()?.with_timezone(&Utc) + chrono::Duration::seconds(1);
    (end > now).then_some(end)
}

pub fn make_credit_window(
    label: &str,
    total: f64,
    left: f64,
    resets_at_ms: Option<i64>,
) -> QuotaWindow {
    let cap = round2(total);
    let rem = round2(left.clamp(0.0, cap));
    let used = round2((cap - rem).max(0.0));
    let used_pct = if cap > 0.0 {
        round2((used / cap * 100.0).clamp(0.0, 100.0))
    } else {
        0.0
    };
    let remaining_pct = round2((100.0 - used_pct).clamp(0.0, 100.0));
    QuotaWindow {
        label: label.to_owned(),
        used_pct: Some(used_pct),
        remaining_pct: Some(remaining_pct),
        used: Some(used),
        limit: Some(cap),
        unit: Some("credits".to_owned()),
        resets_at_ms,
    }
}

pub fn is_reward(item: &Value) -> bool {
    item["PackageCode"]
        .as_str()
        .is_some_and(|code| REWARD_PACKAGES.contains(&code))
}

pub fn amount(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(text) => {
            let text = text.trim();
            (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
                .then(|| text.parse().ok())
                .flatten()
        }
        _ => None,
    }
    .filter(|n: &f64| n.is_finite() && *n >= 0.0)
}

pub fn round2(n: f64) -> f64 {
    (n * 100.0).round() / 100.0
}
