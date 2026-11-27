//! WorkBuddy 429 rate-limit / quota-ceiling detection and Beijing CST reset parsing.
use chrono::{FixedOffset, NaiveDateTime, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkBuddyLimitHit {
    pub model: String,
    pub route: Option<String>,
    pub window: String,
    pub reset_ms: i64,
    pub observed_ms: i64,
}

impl WorkBuddyLimitHit {
    pub fn row_id(&self) -> String {
        format!("limit:{}:{}", self.model, self.window)
    }

    pub fn activity_summary(&self) -> String {
        let label = window_label(&self.window);
        if self.model.is_empty() || self.model == "Unknown" {
            format!("触发 429 限流 ({label})")
        } else {
            format!("触发 429 限流 ({label} · {})", self.model)
        }
    }
}

fn error_status(error: &Value) -> Option<i64> {
    error["status"]
        .as_i64()
        .or_else(|| {
            error["status"]
                .as_f64()
                .filter(|f| f.is_finite() && *f == f.round())
                .map(|f| f as i64)
        })
        .or_else(|| error["status"].as_str().and_then(|s| s.parse::<i64>().ok()))
}

fn non_empty_str(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty())
}

/// Parses vendor CST (UTC+8) reset timestamps like `"2026-11-10 23:00:00 重置"`.
pub fn parse_beijing_reset_ms(message: &str) -> Option<i64> {
    let suffix_idx = message.find(" 重置")?;
    if suffix_idx < 19 {
        return None;
    }
    let slice = message.get(suffix_idx - 19..suffix_idx)?;
    let naive = NaiveDateTime::parse_from_str(slice, "%Y-%m-%d %H:%M:%S").ok()?;
    let tz = FixedOffset::east_opt(8 * 3600)?;
    Some(tz.from_local_datetime(&naive).single()?.timestamp_millis())
}

/// Detects WorkBuddy 429 plan-ceiling errors on `status == "incomplete"` lines.
pub fn parse_limit_hit(
    v: &Value,
    observed_ms: Option<i64>,
    last_call: Option<(&str, Option<&str>)>,
) -> Option<WorkBuddyLimitHit> {
    let observed_ms = observed_ms?;
    if v["status"].as_str() != Some("incomplete") {
        return None;
    }
    let error = &v["providerData"]["error"];
    if error_status(error) != Some(429) {
        return None;
    }
    let message = non_empty_str(&error["message"])?;
    let (model, route) = last_call.unwrap_or(("Unknown", None));
    let window = [
        ("5h", "5 小时"),
        ("5h", "5小时"),
        ("day", "每日"),
        ("week", "每周"),
        ("month", "每月"),
    ]
    .into_iter()
    .find_map(|(w, phrase)| message.contains(phrase).then_some(w))?;
    let reset_ms = parse_beijing_reset_ms(message)?;
    Some(WorkBuddyLimitHit {
        model: model.to_owned(),
        route: route.filter(|r| !r.is_empty()).map(str::to_owned),
        window: window.to_owned(),
        reset_ms,
        observed_ms,
    })
}

/// Returns `true` when a transcript line indicates any HTTP 429 rate-limit / quota exhaustion,
/// even if the vendor message omits a CST reset timestamp.
pub fn is_generic_rate_limit(v: &Value) -> bool {
    let error = &v["providerData"]["error"];
    if error_status(error) == Some(429) {
        return true;
    }
    if error_status(&v["error"]) == Some(429) {
        return true;
    }
    if let Some(msg) = non_empty_str(&error["message"]).or_else(|| non_empty_str(&v["error"]["message"])) {
        let lower = msg.to_ascii_lowercase();
        if lower.contains("rate limit")
            || lower.contains("too many requests")
            || lower.contains("quota exceeded")
            || msg.contains("配额已用完")
            || msg.contains("请求过于频繁")
        {
            return true;
        }
    }
    false
}

pub fn window_label(window: &str) -> &'static str {
    match window {
        "5h" => "5-hour usage limit",
        "day" => "Daily usage limit",
        "week" => "Weekly usage limit",
        _ => "Monthly usage limit",
    }
}

#[allow(dead_code)]
pub fn window_duration_seconds(window: &str) -> f64 {
    match window {
        "5h" => 5.0 * 3600.0,
        "day" => 86_400.0,
        "week" => 7.0 * 86_400.0,
        _ => 30.0 * 86_400.0,
    }
}
