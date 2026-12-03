//! Response parser for Qoder `/sash/api/v2/me/usage`, `big_model_credits`, and cached `creditUsage`.
use crate::agents::common::parse_rfc3339_ms;
use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow};
use crate::protocol::AgentKind;
use serde_json::Value;

pub(crate) fn txt(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim()).filter(|s| !s.is_empty()).map(str::to_owned),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub(crate) fn plan_name(v: &Value) -> Option<String> {
    ["plan_tier_name", "planTierName", "tier_name", "tierName", "planName", "name"]
        .into_iter()
        .find_map(|k| txt(&v[k]))
}

fn field<'a>(obj: &'a Value, c: &str, s: &str) -> &'a Value {
    if obj[c].is_null() { &obj[s] } else { &obj[c] }
}

fn amt(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite() && *n >= 0.0)
}

fn parse_reset(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n
            .as_i64()
            .filter(|&at| at > 0)
            .map(|at| if at > 10_000_000_000 { at } else { at * 1000 }),
        Value::String(s) => parse_rfc3339_ms(s),
        _ => None,
    }
}

fn quota_summary(container: &Value) -> Option<(f64, f64, Option<f64>)> {
    let s = field(container, "quotaSummary", "quota_summary");
    if !s.is_object() {
        return None;
    }
    let used = amt(field(s, "usedValue", "used_value"))?;
    let total = amt(field(s, "limitValue", "limit_value"))?;
    let pct = amt(field(s, "usagePercentage", "usage_percentage"));
    Some((used, total, pct))
}

fn push_win(
    out: &mut Vec<QuotaWindow>,
    label: &str,
    used: f64,
    total: f64,
    given: Option<f64>,
    reset: Option<i64>,
) {
    if total <= 0.0 {
        return;
    }
    let pct = given.unwrap_or(used / total * 100.0).clamp(0.0, 100.0);
    out.push(QuotaWindow {
        label: label.into(),
        used_pct: Some(pct),
        remaining_pct: Some((100.0 - pct).clamp(0.0, 100.0)),
        used: Some(used),
        limit: Some(total),
        unit: Some("credits".into()),
        resets_at_ms: reset,
    });
}

pub(crate) fn parse_qoder_usage(
    agent: AgentKind,
    id_prefix: &str,
    label: &str,
    account_label: Option<String>,
    raw: &Value,
    now_ms: i64,
) -> Option<AccountQuotaView> {
    let root = raw
        .get("result")
        .or_else(|| raw.get("data"))
        .filter(|v| v.is_object())
        .unwrap_or(raw);
    let usage = root
        .get("qoderUsage")
        .or_else(|| root.get("qoder_usage"))
        .filter(|v| v.is_object())
        .unwrap_or(root);
    let reset = parse_reset(field(usage, "expiresAt", "expires_at"))
        .or_else(|| parse_reset(field(usage, "nextResetAt", "next_reset_at")))
        .or_else(|| parse_reset(field(root, "nextResetAt", "next_reset_at")));

    let mut windows = Vec::new();
    let uq = field(usage, "userQuota", "user_quota");
    if uq.is_object() {
        if let (Some(u), Some(t)) = (
            amt(field(uq, "used", "used_value")),
            amt(&uq["total"]).or_else(|| amt(field(uq, "limit", "limit_value"))),
        ) {
            let aq = field(usage, "addOnQuota", "add_on_quota");
            let au = amt(field(aq, "used", "used_value")).unwrap_or(0.0);
            let at = amt(&aq["total"])
                .or_else(|| amt(field(aq, "limit", "limit_value")))
                .unwrap_or(0.0);
            let given = (at <= 0.0)
                .then(|| amt(&uq["percentage"]).or_else(|| amt(field(uq, "usagePercentage", "usage_percentage"))))
                .flatten();
            push_win(&mut windows, "Model credits", u + au, t + at, given, reset);
        }
    } else if let Some((u, t, g)) = quota_summary(field(usage, "totalQuota", "total_quota")) {
        let (su, st, _) = quota_summary(field(usage, "sharedQuota", "shared_quota"))
            .unwrap_or((0.0, 0.0, None));
        let given = (st <= 0.0 && su <= 0.0).then_some(g).flatten();
        push_win(&mut windows, "Model credits", u + su, t + st, given, reset);
    } else if let Some(t) = amt(&usage["totalCredits"])
        .or_else(|| amt(&usage["total"]))
        .or_else(|| amt(field(usage, "limit", "limit_value")))
    {
        let u = amt(&usage["usedCredits"])
            .or_else(|| amt(field(usage, "used", "used_value")))
            .unwrap_or(0.0);
        push_win(&mut windows, "Credits", u, t, amt(&usage["percentage"]), reset);
    }

    let org = field(usage, "orgResourcePackage", "org_resource_package");
    let org = if org.is_object() {
        org
    } else {
        field(root, "orgResourcePackage", "org_resource_package")
    };
    if org["available"] != false {
        if let (Some(cap), Some(used)) = (amt(&org["cap"]), amt(field(org, "used", "used_value"))) {
            push_win(
                &mut windows,
                "Organization credits",
                used,
                cap,
                None,
                parse_reset(field(org, "expiresAt", "expires_at")),
            );
        }
    }

    if windows.is_empty() {
        return None;
    }
    let plan = plan_name(usage).or_else(|| plan_name(root));
    Some(AccountQuotaView {
        id: format!("{id_prefix}:{}", account_label.as_deref().unwrap_or("default")),
        agent,
        provider: label.into(),
        account_label,
        plan,
        status: if windows.iter().any(|w| w.used_pct.unwrap_or(0.0) >= 100.0) {
            QuotaStatus::RateLimited
        } else {
            QuotaStatus::Ok
        },
        windows,
        balance: None,
        balance_currency: None,
        note: None,
        updated_at_ms: now_ms,
        reset_credits: None,
    })
}
