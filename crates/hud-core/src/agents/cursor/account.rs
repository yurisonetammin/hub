use crate::agents::common::with_readonly_sqlite;
use crate::agents::crypto::{unseal_safe_storage, unseal_safe_storage_dir};
use crate::agents::cursor::periods::{
    parse_current_period, parse_summary_period, percentage, BillingPeriod,
};
pub use crate::agents::cursor::sign_in::{
    read_sign_in_from_conn, read_sign_in_with_unsealer, CursorSignIn, SignInError,
};
use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext};
use crate::protocol::AgentKind;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

pub const USAGE_SUMMARY_URL: &str = "https://cursor.com/api/usage-summary";
pub const USAGE_COOKIE_NAME: &str = "WorkosCursorSessionToken";
const DASHBOARD_PERIOD_URL: &str =
    "https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage";

fn is_merged_plan(plan: &Value) -> bool {
    plan.as_str().is_some_and(|raw| {
        let lower = raw.trim().to_ascii_lowercase();
        matches!(lower.as_str(), "plus" | "premium" | "super") || lower.starts_with("unified_")
    })
}

/// Builds an `AccountQuotaView` from Cursor summary + period responses.
pub fn build_account_quota(
    sign_in: &CursorSignIn,
    summary_body: &Value,
    period: &BillingPeriod,
    now_ms: i64,
) -> AccountQuotaView {
    let mut windows = Vec::new();
    let push_win = |out: &mut Vec<QuotaWindow>, label: &str, pct: Option<f64>| {
        if let Some(p) = pct {
            let clamped = p.clamp(0.0, 100.0);
            out.push(QuotaWindow {
                label: label.to_string(),
                used_pct: Some(clamped),
                remaining_pct: Some((100.0 - clamped).max(0.0)),
                used: None,
                limit: None,
                unit: Some("%".to_string()),
                resets_at_ms: period.resets_at_ms,
            });
        }
    };

    push_win(&mut windows, "Included usage", period.included_pct);
    push_win(&mut windows, "Cursor Models", period.first_party_pct);
    push_win(&mut windows, "Other Models", period.third_party_pct);
    push_win(
        &mut windows,
        "Individual spend limit",
        percentage(&summary_body["individualUsage"]["overall"]),
    );
    push_win(
        &mut windows,
        "Pooled usage",
        percentage(&summary_body["teamUsage"]["pooled"]),
    );
    push_win(
        &mut windows,
        "On-demand usage",
        percentage(&summary_body["individualUsage"]["onDemand"]),
    );

    let status = if windows.iter().any(|w| w.used_pct.unwrap_or(0.0) >= 100.0) {
        QuotaStatus::RateLimited
    } else if windows.is_empty() {
        QuotaStatus::Unavailable
    } else {
        QuotaStatus::Ok
    };

    let plan = summary_body["membershipType"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(format_plan_name);

    let note = windows
        .is_empty()
        .then(|| "Cursor is connected; this plan reports no quota percentage.".to_string());

    AccountQuotaView {
        id: format!("cursor:{}", sign_in.user),
        agent: AgentKind::Cursor,
        provider: "Cursor".to_string(),
        account_label: sign_in.email.clone().or_else(|| Some(sign_in.user.clone())),
        plan,
        status,
        windows,
        balance: None,
        balance_currency: None,
        note,
        updated_at_ms: now_ms, reset_credits: None,
    }
}

fn format_plan_name(raw: &str) -> String {
    match raw.to_ascii_lowercase().as_str() {
        "pro" => "Pro".to_string(),
        "pro_plus" | "proplus" => "Pro+".to_string(),
        "ultra" | "unified_ultra" => "Ultra".to_string(),
        "plus" => "Plus".to_string(),
        "premium" => "Premium".to_string(),
        "super" => "SuperGrok".to_string(),
        other => other.to_string(),
    }
}

fn fetch_usage_summary(sign_in: &CursorSignIn) -> Result<Value, String> {
    let cookie = format!("{}%3A%3A{}", sign_in.user, sign_in.token);
    fetch_summary_with_cookie(&cookie)
}

fn fetch_summary_with_cookie(cookie: &str) -> Result<Value, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("http client: {e}"))?;
    let resp = client
        .get(USAGE_SUMMARY_URL)
        .header("Cookie", format!("{USAGE_COOKIE_NAME}={cookie}"))
        .header("Accept", "application/json")
        .send()
        .map_err(|e| format!("usage-summary unreachable: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let body: Value = resp.json().map_err(|e| format!("invalid json: {e}"))?;
    if !body["individualUsage"].is_object()
        && !body["teamUsage"].is_object()
        && !body["membershipType"].is_string()
    {
        return Err("unsupported summary format".into());
    }
    Ok(body)
}

/// Read the same-origin usage endpoint with the session from HUD's own login window.
pub fn poll_web_account(cookie: &str, now_ms: i64) -> AccountQuotaView {
    let (user, token) = cookie.split_once("%3A%3A").or_else(|| cookie.split_once("%3a%3a")).or_else(|| cookie.split_once("::")).unwrap_or_default();
    let user = if user.is_empty() || user.len() > 160 || !user.bytes().all(|b| b.is_ascii_graphic()) {
        "web"
    } else {
        user
    };
    let mut view = match fetch_summary_with_cookie(cookie) {
        Ok(body) => quota_with_period(
            &CursorSignIn { user: user.to_owned(), token: token.to_owned(), email: None },
            &body, now_ms,
        ),
        Err(error) => {
            let status = match error.as_str() {
                "HTTP 401" | "HTTP 403" | "HTTP 302" | "HTTP 303" => QuotaStatus::AuthRequired,
                _ => QuotaStatus::Unavailable,
            };
            status_view(status, error, now_ms)
        }
    };
    view.id = format!("cursor:{user}");
    view.provider = "Cursor Web".to_owned();
    view.account_label = None;
    view
}

fn quota_with_period(sign_in: &CursorSignIn, summary: &Value, now_ms: i64) -> AccountQuotaView {
    if !is_merged_plan(&summary["membershipType"]) {
        return build_account_quota(sign_in, summary, &parse_summary_period(summary), now_ms);
    }
    let usage = (!sign_in.token.is_empty()).then(|| fetch_current_period(&sign_in.token))
        .and_then(Result::ok).and_then(|reply| parse_current_period(&reply));
    let mut view = build_account_quota(sign_in, summary, &usage.clone().unwrap_or_default(), now_ms);
    if usage.is_none() {
        view.note = Some("Cursor's current merged-plan quota is unavailable.".into());
    }
    view
}

fn fetch_current_period(token: &str) -> Result<Value, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("http client: {e}"))?;
    let resp = client
        .post(DASHBOARD_PERIOD_URL)
        .header("Authorization", format!("Bearer {token}"))
        .header("Connect-Protocol-Version", "1")
        .json(&json!({}))
        .send()
        .map_err(|e| format!("GetCurrentPeriodUsage unreachable: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    resp.json::<Value>().map_err(|e| format!("invalid json: {e}"))
}

fn status_view(status: QuotaStatus, note: impl Into<String>, now_ms: i64) -> AccountQuotaView {
    AccountQuotaView {
        id: "cursor:local".to_string(),
        agent: AgentKind::Cursor,
        provider: "Cursor".to_string(),
        account_label: None,
        plan: None,
        status,
        windows: Vec::new(),
        balance: None,
        balance_currency: None,
        note: Some(note.into()),
        updated_at_ms: now_ms, reset_credits: None,
    }
}

fn read_db_sign_in(db_path: &Path, ctx: &ScanContext) -> Option<Result<CursorSignIn, SignInError>> {
    let cursor_dir = db_path.parent().and_then(Path::parent).and_then(Path::parent);
    with_readonly_sqlite(db_path, |conn| {
        Ok(read_sign_in_with_unsealer(conn, ctx.now_ms, |encrypted| {
            if let Some(dir) = cursor_dir {
                if let Ok(plain) = unseal_safe_storage_dir(dir, "Cursor", encrypted) {
                    return Ok(plain);
                }
            }
            if let Some(appdata) = ctx.appdata.as_deref() {
                return unseal_safe_storage(appdata, "Cursor", encrypted);
            }
            Err("Cursor Local State unavailable".into())
        }))
    })
    .ok()
}

/// Reads Cursor's decrypted local desktop sign-in if available and unexpired (also reused by Grok Bot).
pub fn read_local_sign_in(ctx: &ScanContext) -> Option<CursorSignIn> {
    for db_path in super::discover_state_dbs(ctx) {
        if let Some(Ok(sign_in)) = read_db_sign_in(&db_path, ctx) {
            return Some(sign_in);
        }
    }
    None
}

fn poll_one_db(db_path: &Path, ctx: &ScanContext) -> Option<AccountQuotaView> {
    let now_ms = ctx.now_ms;
    let sign_in_res = read_db_sign_in(db_path, ctx)?;

    let sign_in = match sign_in_res {
        Ok(s) => s,
        Err(SignInError::Missing) => return None,
        Err(SignInError::SignedOut) => {
            return Some(status_view(
                QuotaStatus::AuthRequired,
                "Sign in to Cursor to read billing quota.",
                now_ms,
            ));
        }
        Err(SignInError::EncryptedToken) => {
            return Some(status_view(
                QuotaStatus::AuthRequired,
                "Cursor token is sealed with OS safe-storage.",
                now_ms,
            ));
        }
        Err(SignInError::Expired) => {
            return Some(status_view(
                QuotaStatus::AuthRequired,
                "Cursor access token expired; open Cursor to refresh.",
                now_ms,
            ));
        }
        Err(SignInError::InvalidFormat(msg)) => {
            return Some(status_view(QuotaStatus::Error, msg, now_ms));
        }
    };

    match fetch_usage_summary(&sign_in) {
        Ok(body) => Some(quota_with_period(&sign_in, &body, now_ms)),
        Err(err) => {
            if let Some(period) = fetch_current_period(&sign_in.token)
                .ok()
                .and_then(|reply| parse_current_period(&reply))
            {
                return Some(build_account_quota(&sign_in, &json!({}), &period, now_ms));
            }
            Some(AccountQuotaView {
                id: format!("cursor:{}", sign_in.user),
                agent: AgentKind::Cursor,
                provider: "Cursor".to_string(),
                account_label: sign_in.email.or(Some(sign_in.user)),
                plan: None,
                status: QuotaStatus::Unavailable,
                windows: Vec::new(),
                balance: None,
                balance_currency: None,
                note: Some(err),
                updated_at_ms: now_ms, reset_credits: None,
            })
        }
    }
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let local_view = super::select::first_readable(
        super::discover_state_dbs(ctx).iter().filter_map(|db| poll_one_db(db, ctx)),
    );
    if let Some(session) = ctx.web_session("cursor", "cursor.com") {
        let web_view = poll_web_account(&session.cookie, ctx.now_ms);
        if matches!(web_view.status, QuotaStatus::Ok | QuotaStatus::RateLimited)
            || local_view.is_none()
        {
            return vec![web_view];
        }
    }
    local_view.into_iter().collect()
}
