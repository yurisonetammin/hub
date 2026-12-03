//! Tencent Coding Copilot HTTP API client shared by WorkBuddy, CodeBuddy, and CodeBuddy CN.
use super::resources::{parse_codebuddy_resources, parse_enterprise_usage};
use super::summary::{earliest_cycle_end, parse_workbuddy_summary, FREE_PACKAGES, PAID_PACKAGES};
use super::vscdb::BuddyAuth;
use crate::agents::types::{AccountQuotaView, QuotaStatus};
use crate::protocol::AgentKind;
use chrono::{DateTime, FixedOffset, Utc};
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::time::Duration;

const USER_AGENT: &str = "AgentHUD/1.0";
const HTTP_TIMEOUT: Duration = Duration::from_secs(6);

pub struct CopilotSpec {
    pub agent: AgentKind,
    pub base: &'static str,
    pub summary_billing: bool,
    pub sign_in_url: &'static str,
}

enum ApiError {
    AuthRequired(String),
    Other(String),
}

pub fn query_copilot(spec: &CopilotSpec, mut auth: BuddyAuth, now_ms: i64) -> AccountQuotaView {
    let client = match Client::builder()
        .timeout(HTTP_TIMEOUT)
        .connect_timeout(Duration::from_secs(4))
        .build()
    {
        Ok(c) => c,
        Err(e) => return error_view(spec.agent, format!("HTTP client error: {e}"), now_ms),
    };

    let base = normalized_base(spec, auth.domain.as_deref());
    if let Ok(profile) = get_accounts(&client, &base, &auth) {
        if auth.email.is_none() {
            auth.email = str_field(&profile["email"]);
        }
        if auth.nickname.is_none() {
            auth.nickname =
                str_field(&profile["nickname"]).or_else(|| str_field(&profile["name"]));
        }
        if auth.enterprise_id.is_none() {
            auth.enterprise_id = str_field(&profile["enterpriseId"]);
        }
    }

    let account_label = auth
        .email
        .clone()
        .or_else(|| auth.nickname.clone())
        .or_else(|| Some(spec.agent.label().to_owned()));
    let now = Utc::now();

    if auth
        .enterprise_id
        .as_deref()
        .is_some_and(|s| !s.is_empty())
    {
        match post_token(
            &client,
            spec,
            &format!("{base}/v2/billing/meter/get-enterprise-user-usage"),
            &auth,
            &json!({}),
        ) {
            Ok(data) => {
                if let Some(view) =
                    parse_enterprise_usage(spec.agent, &data, account_label.clone(), now)
                {
                    return view;
                }
            }
            Err(ApiError::AuthRequired(msg)) => {
                return auth_required_view(spec.agent, msg, now_ms);
            }
            Err(ApiError::Other(msg)) => return error_view(spec.agent, msg, now_ms),
        }
    }

    let res = if spec.summary_billing {
        query_workbuddy_summary(&client, spec, &base, &auth, account_label, now)
    } else {
        query_codebuddy_resources(&client, spec, &base, &auth, account_label, now)
    };
    match res {
        Ok(view) => view,
        Err(ApiError::AuthRequired(msg)) => auth_required_view(spec.agent, msg, now_ms),
        Err(ApiError::Other(msg)) => error_view(spec.agent, msg, now_ms),
    }
}

pub fn auth_required_view(agent: AgentKind, note: String, now_ms: i64) -> AccountQuotaView {
    AccountQuotaView {
        id: format!("{}:account", agent.cli_arg()),
        agent,
        provider: agent.cli_arg().to_owned(),
        account_label: None,
        plan: None,
        status: QuotaStatus::AuthRequired,
        windows: Vec::new(),
        balance: None,
        balance_currency: Some("credits".to_owned()),
        note: Some(note),
        updated_at_ms: now_ms, reset_credits: None,
    }
}

fn query_workbuddy_summary(
    client: &Client,
    spec: &CopilotSpec,
    base: &str,
    auth: &BuddyAuth,
    account_label: Option<String>,
    now: DateTime<Utc>,
) -> Result<AccountQuotaView, ApiError> {
    let summary = post_token(
        client,
        spec,
        &format!("{base}/billing/meter/get-user-resource-summary"),
        auth,
        &json!({}),
    )?;
    let reset_ms = token_cycle_end(client, spec, base, auth, PAID_PACKAGES, false, now)
        .or_else(|| token_cycle_end(client, spec, base, auth, FREE_PACKAGES, true, now))
        .map(|dt| dt.timestamp_millis());
    parse_workbuddy_summary(&summary, account_label, reset_ms, now.timestamp_millis())
        .map_err(ApiError::Other)
}

fn query_codebuddy_resources(
    client: &Client,
    spec: &CopilotSpec,
    base: &str,
    auth: &BuddyAuth,
    account_label: Option<String>,
    now: DateTime<Utc>,
) -> Result<AccountQuotaView, ApiError> {
    let china = FixedOffset::east_opt(8 * 3600).unwrap();
    let cst_now = now.with_timezone(&china);
    let end_range = (cst_now + chrono::Duration::days(3650))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    let data = post_token(
        client,
        spec,
        &format!("{base}/v2/billing/meter/get-user-resource"),
        auth,
        &json!({
            "PageNumber": 1,
            "PageSize": 100,
            "ProductCode": "p_tcaca",
            "Status": [0, 3],
            "PackageEndTimeRangeBegin": cst_now.format("%Y-%m-%d %H:%M:%S").to_string(),
            "PackageEndTimeRangeEnd": end_range,
        }),
    )?;
    parse_codebuddy_resources(spec.agent, &data, account_label, now).map_err(ApiError::Other)
}

fn token_cycle_end(
    client: &Client,
    spec: &CopilotSpec,
    base: &str,
    auth: &BuddyAuth,
    codes: &[&str],
    free: bool,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let route = if free {
        "get-user-resource-free-packages"
    } else {
        "get-user-resource-paid-packages"
    };
    let page = post_token(
        client,
        spec,
        &format!("{base}/billing/meter/{route}"),
        auth,
        &json!({"PageNumber": 1, "PageSize": 100, "PackageCodes": codes, "Status": [0, 3]}),
    )
    .ok()?;
    earliest_cycle_end(&page, free, now)
}

fn get_accounts(client: &Client, base: &str, auth: &BuddyAuth) -> Result<Value, String> {
    let mut req = client
        .get(format!("{base}/v2/plugin/accounts"))
        .header("Accept", "application/json, text/plain, */*")
        .header("User-Agent", USER_AGENT)
        .header("Authorization", format!("Bearer {}", auth.access_token));
    req = apply_buddy_headers(req, auth);
    let resp = req.send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("status {}", resp.status().as_u16()));
    }
    let root: Value = resp.json().map_err(|e| e.to_string())?;
    Ok(root["data"]
        .as_array()
        .and_then(|arr| arr.first())
        .cloned()
        .unwrap_or_else(|| root["data"].clone()))
}

fn post_token(
    client: &Client,
    spec: &CopilotSpec,
    url: &str,
    auth: &BuddyAuth,
    body: &Value,
) -> Result<Value, ApiError> {
    let mut req = client
        .post(url)
        .header("Accept", "application/json, text/plain, */*")
        .header("User-Agent", USER_AGENT)
        .header("Authorization", format!("Bearer {}", auth.access_token))
        .json(body);
    req = apply_buddy_headers(req, auth);
    let resp = req.send().map_err(|e| {
        ApiError::Other(format!("{} billing request failed: {e}", spec.agent.label()))
    })?;
    let status = resp.status().as_u16();
    if status == 401 || status == 403 {
        return Err(ApiError::AuthRequired(format!(
            "{} sign-in expired (HTTP {status}); please sign in again at {}.",
            spec.agent.label(),
            spec.sign_in_url
        )));
    }
    if !resp.status().is_success() {
        return Err(ApiError::Other(format!(
            "{} billing returned HTTP {status}.",
            spec.agent.label()
        )));
    }
    let root: Value = resp.json().map_err(|e| {
        ApiError::Other(format!(
            "{} billing JSON decode failed: {e}",
            spec.agent.label()
        ))
    })?;
    if let Some(code) = root["code"].as_i64() {
        if code != 0 && code != 200 {
            return Err(ApiError::Other(format!(
                "{} billing service answered code {code}.",
                spec.agent.label()
            )));
        }
    }
    root.get("data")
        .filter(|d| d.is_object())
        .cloned()
        .ok_or_else(|| {
            ApiError::Other(format!(
                "{} credit usage has an unsupported format.",
                spec.agent.label()
            ))
        })
}

fn apply_buddy_headers(
    mut req: reqwest::blocking::RequestBuilder,
    auth: &BuddyAuth,
) -> reqwest::blocking::RequestBuilder {
    if let Some(uid) = auth.uid.as_deref() {
        req = req.header("X-User-Id", uid);
    }
    if let Some(eid) = auth.enterprise_id.as_deref() {
        req = req.header("X-Enterprise-Id", eid).header("X-Tenant-Id", eid);
    }
    if let Some(domain) = auth.domain.as_deref() {
        req = req.header("X-Domain", domain);
    }
    req
}

fn normalized_base(spec: &CopilotSpec, domain: Option<&str>) -> String {
    if let Some(raw) = domain {
        let host = raw
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/');
        let ok = match spec.agent {
            AgentKind::CodeBuddy => host == "www.codebuddy.ai" || host == "copilot.codebuddy.ai",
            AgentKind::CodeBuddyCn => host == "www.codebuddy.cn" || host == "copilot.tencent.com",
            _ => host == "copilot.tencent.com" || host == "www.workbuddy.cn",
        };
        if ok {
            return format!("https://{host}");
        }
    }
    spec.base.to_owned()
}

fn error_view(agent: AgentKind, note: String, now_ms: i64) -> AccountQuotaView {
    AccountQuotaView {
        id: format!("{}:account", agent.cli_arg()),
        agent,
        provider: agent.cli_arg().to_owned(),
        account_label: None,
        plan: None,
        status: QuotaStatus::Error,
        windows: Vec::new(),
        balance: None,
        balance_currency: Some("credits".to_owned()),
        note: Some(note),
        updated_at_ms: now_ms, reset_credits: None,
    }
}

fn str_field(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}
