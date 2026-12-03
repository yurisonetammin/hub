//! Web fallback reader for WorkBuddy (`https://www.workbuddy.cn`) using a captured `WebSession`.
use super::copilot::auth_required_view;
use super::summary::{earliest_cycle_end, parse_workbuddy_summary, FREE_PACKAGES, PAID_PACKAGES};
use crate::agents::crypto::WebSession;
use crate::agents::types::{AccountQuotaView, QuotaStatus};
use crate::protocol::AgentKind;
use chrono::{DateTime, Utc};
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::time::Duration;

const WEB_ORIGIN: &str = "https://www.workbuddy.cn";
const WEB_REFERER: &str = "https://www.workbuddy.cn/profile/plans-usage";
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);

pub fn poll_workbuddy_web(session: &WebSession, now_ms: i64) -> AccountQuotaView {
    let client = match Client::builder()
        .timeout(HTTP_TIMEOUT)
        .connect_timeout(Duration::from_secs(4))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(c) => c,
        Err(e) => return web_error_view(format!("WorkBuddy HTTP client error: {e}"), now_ms),
    };

    let summary = match post_web(
        &client,
        session,
        "/billing/meter/get-user-resource-summary",
        &json!({}),
    ) {
        Ok(data) => data,
        Err(WebErr::SignedOut(msg)) => return auth_required_view(AgentKind::WorkBuddy, msg, now_ms),
        Err(WebErr::Other(msg)) => return web_error_view(msg, now_ms),
    };

    let now = Utc::now();
    let reset_ms = web_cycle_end(&client, session, PAID_PACKAGES, false, now)
        .or_else(|| web_cycle_end(&client, session, FREE_PACKAGES, true, now))
        .map(|at| at.timestamp_millis());

    match parse_workbuddy_summary(&summary, Some("www.workbuddy.cn".to_owned()), reset_ms, now_ms) {
        Ok(mut view) => {
            view.id = "workbuddy:www.workbuddy.cn".to_owned();
            view
        }
        Err(msg) => web_error_view(msg, now_ms),
    }
}

enum WebErr {
    SignedOut(String),
    Other(String),
}

fn post_web(
    client: &Client,
    session: &WebSession,
    path: &str,
    body: &Value,
) -> Result<Value, WebErr> {
    let resp = client
        .post(format!("{WEB_ORIGIN}{path}"))
        .header("Cookie", &session.cookie)
        .header("User-Agent", &session.user_agent)
        .header("Accept", "application/json")
        .header("Origin", WEB_ORIGIN)
        .header("Referer", WEB_REFERER)
        .json(body)
        .send()
        .map_err(|e| WebErr::Other(format!("WorkBuddy web billing request failed: {e}")))?;
    let status = resp.status().as_u16();
    if matches!(status, 401 | 403 | 300..=399) {
        return Err(WebErr::SignedOut(
            "WorkBuddy web sign-in expired; please sign in again.".to_owned(),
        ));
    }
    if !resp.status().is_success() {
        return Err(WebErr::Other(format!("WorkBuddy web billing returned HTTP {status}.")));
    }
    let root: Value = resp
        .json()
        .map_err(|e| WebErr::Other(format!("WorkBuddy web JSON decode failed: {e}")))?;
    let code_val = root["code"].as_i64().or_else(|| {
        root["code"]
            .as_str()
            .and_then(|s| s.trim().parse::<i64>().ok())
    });
    if let Some(code) = code_val {
        if code != 0 && code != 200 {
            if matches!(code, 401 | 403 | 1001) {
                return Err(WebErr::SignedOut(
                    "WorkBuddy web sign-in ended; please sign in again.".to_owned(),
                ));
            }
            return Err(WebErr::Other(format!(
                "WorkBuddy web service answered code {code}."
            )));
        }
    }
    root.get("data")
        .filter(|d| d.is_object())
        .cloned()
        .ok_or_else(|| WebErr::Other("WorkBuddy credit usage has an unsupported format.".to_owned()))
}

fn web_cycle_end(
    client: &Client,
    session: &WebSession,
    codes: &[&str],
    free: bool,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let path = if free {
        "/billing/meter/get-user-resource-free-packages"
    } else {
        "/billing/meter/get-user-resource-paid-packages"
    };
    let page = post_web(
        client,
        session,
        path,
        &json!({"PageNumber": 1, "PageSize": 100, "PackageCodes": codes, "Status": [0, 3]}),
    )
    .ok()?;
    earliest_cycle_end(&page, free, now)
}

fn web_error_view(note: String, now_ms: i64) -> AccountQuotaView {
    AccountQuotaView {
        id: "workbuddy:www.workbuddy.cn".to_owned(),
        agent: AgentKind::WorkBuddy,
        provider: "workbuddy".to_owned(),
        account_label: None,
        plan: None,
        status: QuotaStatus::Error,
        windows: Vec::new(),
        balance: None,
        balance_currency: Some("credits".to_owned()),
        note: Some(note),
        updated_at_ms: now_ms,
        reset_credits: None,
    }
}
