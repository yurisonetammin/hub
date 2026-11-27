use crate::agents::common::parse_rfc3339_ms;
use serde_json::Value;

/// Plan meters for one Cursor billing period: included, first-party (auto),
/// third-party (api) percentages, plus cycle reset timestamp.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BillingPeriod {
    pub included_pct: Option<f64>,
    pub first_party_pct: Option<f64>,
    pub third_party_pct: Option<f64>,
    pub resets_at_ms: Option<i64>,
}

fn nonneg_f64(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .filter(|n| n.is_finite() && *n >= 0.0)
}

/// Computes `used / limit * 100.0` for an enabled Cursor spending pool.
pub fn percentage(pool: &Value) -> Option<f64> {
    if pool["enabled"] == false {
        return None;
    }
    let used = nonneg_f64(&pool["used"])?;
    let limit = nonneg_f64(&pool["limit"]).filter(|l| *l > 0.0)?;
    Some((used / limit * 100.0).min(100.0))
}

/// Parses billing period from `https://cursor.com/api/usage-summary`.
pub fn parse_summary_period(body: &Value) -> BillingPeriod {
    let resets_at_ms = body["billingCycleEnd"]
        .as_str()
        .and_then(parse_rfc3339_ms);
    let plan = &body["individualUsage"]["plan"];
    let included_pct = (plan["enabled"] != false)
        .then(|| nonneg_f64(&plan["totalPercentUsed"]).or_else(|| percentage(plan)))
        .flatten();
    BillingPeriod {
        included_pct,
        first_party_pct: nonneg_f64(&plan["autoPercentUsed"]),
        third_party_pct: nonneg_f64(&plan["apiPercentUsed"]),
        resets_at_ms,
    }
}

/// Parses billing period from `DashboardService/GetCurrentPeriodUsage`
/// (supports both SuperGrok percentage-metered and Pro/Pro+/Ultra cents-metered plans).
pub fn parse_current_period(reply: &Value) -> Option<BillingPeriod> {
    let plan = reply.get("planUsage").filter(|p| p.is_object())?;
    let resets_at_ms = reply["billingCycleEnd"]
        .as_str()
        .and_then(|s| s.parse::<i64>().ok())
        .or_else(|| reply["billingCycleEnd"].as_i64())
        .filter(|ms| *ms > 0);

    let pct_keys = ["totalPercentUsed", "autoPercentUsed", "apiPercentUsed"];
    let [included_pct, first_party_pct, third_party_pct] =
        if pct_keys.iter().any(|k| !plan[*k].is_null()) {
            pct_keys.map(|k| match &plan[k] {
                Value::Null => Some(0.0),
                v => nonneg_f64(v).map(|p| p.min(100.0)),
            })
        } else {
            let share = |spend: &str, limit: &str| {
                let lim = nonneg_f64(&plan[limit]).filter(|l| *l > 0.0)?;
                let spent = nonneg_f64(&plan[spend]).unwrap_or(0.0);
                Some((spent / lim * 100.0).min(100.0))
            };
            [
                share("includedSpend", "limit"),
                share("autoSpend", "autoLimit"),
                share("apiSpend", "apiLimit"),
            ]
        };

    Some(BillingPeriod {
        included_pct,
        first_party_pct,
        third_party_pct,
        resets_at_ms,
    })
}
