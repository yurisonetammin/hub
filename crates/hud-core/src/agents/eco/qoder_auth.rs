//! Qoder, Qoder CN, and QoderWork credential unsealing (`auth.v1.dat`, `state.vscdb`) + WebSession fallback.
use super::qoder::{QoderSpec, SPECS};
use super::qoder_parse::{parse_qoder_usage, plan_name, txt};
use crate::agents::common::with_readonly_sqlite;
use crate::agents::crypto::{unseal_safe_storage_apps, unseal_vscode_secret, WebSession};
use crate::agents::types::{AccountQuotaView, QuotaStatus, ScanContext};
use crate::protocol::AgentKind;
use reqwest::blocking::Client;
use rusqlite::types::ValueRef;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::time::Duration;

const MAX_AUTH_DAT: u64 = 512 * 1024;
const KEY_USER: &str = "secret://aicoding.auth.userInfo";
const KEY_PLAN: &str = "secret://aicoding.auth.userPlan";
const KEY_USAGE: &str = "secret://aicoding.auth.creditUsage";

struct QoderLocal {
    token: Option<String>,
    user_id: Option<String>,
    email: Option<String>,
    login_source: Option<String>,
    dedicated_openapi: Option<String>,
    cached_plan: Option<String>,
    cached_usage: Option<Value>,
}

pub(crate) fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let mut out = Vec::new();
    for spec in &SPECS {
        let mut local_view = None;
        if let Some(appdata) = ctx.appdata.as_deref() {
            if let Some(local) = read_local(appdata, spec) {
                if let Some(view) = fetch_local(spec, &local, ctx.now_ms) {
                    if matches!(view.status, QuotaStatus::Ok | QuotaStatus::RateLimited) {
                        out.push(view);
                        continue;
                    }
                    local_view = Some(view);
                }
            }
        }
        if let Some(host) = spec.web_host {
            let session = ctx.web_session(spec.provider, host).or_else(|| {
                (spec.china || spec.agent == AgentKind::QoderWork)
                    .then(|| ctx.web_session("qoder", host))
                    .flatten()
            });
            if let Some(session) = session {
                if let Some(view) = fetch_web(spec, host, session, ctx.now_ms) {
                    if matches!(view.status, QuotaStatus::Ok | QuotaStatus::RateLimited)
                        || local_view.is_none()
                    {
                        out.push(view);
                        continue;
                    }
                }
            }
        }
        if let Some(view) = local_view {
            out.push(view);
        }
    }
    out
}

pub fn poll_web_session(agent: AgentKind, session: &WebSession, now_ms: i64) -> Option<AccountQuotaView> {
    let spec = SPECS.iter().find(|s| s.agent == agent)?;
    let host = spec.web_host?;
    fetch_web(spec, host, session, now_ms)
}

fn read_local(appdata: &Path, spec: &QoderSpec) -> Option<QoderLocal> {
    read_auth_dat(appdata, spec).or_else(|| read_vscdb(appdata, spec))
}

fn read_auth_dat(appdata: &Path, spec: &QoderSpec) -> Option<QoderLocal> {
    let auth_path = appdata.join(spec.dat_dir).join("auth.v1.dat");
    let meta = fs::metadata(&auth_path).ok()?;
    if !meta.is_file() || meta.len() > MAX_AUTH_DAT {
        return None;
    }
    let bytes = fs::read(&auth_path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let plain = if bytes.starts_with(b"{") {
        String::from_utf8(bytes).ok()?
    } else {
        unseal_safe_storage_apps(appdata, spec.dat_apps, spec.label, &bytes).ok()?
    };
    let root: Value = serde_json::from_str(&plain).ok()?;
    parse_user_info(&root, None, None, None)
}

pub(crate) fn read_vscdb_conn(conn: &rusqlite::Connection) -> Result<Vec<(String, String)>, String> {
    let mut stmt = conn
        .prepare("SELECT key, value FROM ItemTable WHERE key IN (?1, ?2, ?3)")
        .map_err(|e| e.to_string())?;
    let mut rows = stmt.query([KEY_USER, KEY_PLAN, KEY_USAGE]).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        let k = match row.get_ref(0).ok() {
            Some(ValueRef::Text(b)) => std::str::from_utf8(b).ok().map(str::to_owned),
            _ => None,
        };
        let v = match row.get_ref(1).ok() {
            Some(ValueRef::Text(b)) | Some(ValueRef::Blob(b)) => {
                std::str::from_utf8(b).ok().map(str::to_owned)
            }
            _ => None,
        };
        if let (Some(key), Some(val)) = (k, v) {
            out.push((key, val));
        }
    }
    Ok(out)
}

fn read_vscdb(appdata: &Path, spec: &QoderSpec) -> Option<QoderLocal> {
    for dir in spec.vscdb_dirs {
        let db = appdata.join(dir).join("User/globalStorage/state.vscdb");
        if !db.is_file() {
            continue;
        }
        let Ok(rows) = with_readonly_sqlite(&db, read_vscdb_conn) else {
            continue;
        };
        let lookup = |target: &str| {
            rows.iter()
                .find(|(k, _)| k == target)
                .map(|(_, v)| v.as_str())
                .filter(|s| !s.trim().is_empty() && *s != "null")
        };
        let Some(raw_user) = lookup(KEY_USER) else { continue; };
        let Ok(user_plain) = unseal_vscode_secret(appdata, spec.vscdb_apps, spec.label, raw_user) else {
            continue;
        };
        let Ok(user_val) = serde_json::from_str::<Value>(&user_plain) else { continue; };
        let plan_val = lookup(KEY_PLAN)
            .and_then(|raw| unseal_vscode_secret(appdata, spec.vscdb_apps, spec.label, raw).ok())
            .and_then(|s| serde_json::from_str::<Value>(&s).ok());
        let usage_val = lookup(KEY_USAGE)
            .and_then(|raw| unseal_vscode_secret(appdata, spec.vscdb_apps, spec.label, raw).ok())
            .and_then(|s| serde_json::from_str::<Value>(&s).ok());
        let dedicated = read_dedicated_openapi(appdata, spec.vscdb_dirs);
        if let Some(local) = parse_user_info(&user_val, plan_val, usage_val, dedicated) {
            return Some(local);
        }
    }
    None
}

fn read_dedicated_openapi(appdata: &Path, dirs: &[&str]) -> Option<String> {
    for dir in dirs {
        let Ok(raw) = fs::read_to_string(appdata.join(dir).join("User/app.json")) else { continue; };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else { continue; };
        if let Some(url) = txt(&val["dedicatedOpenapi"])
            .or_else(|| txt(&val["openapiEndpoint"]))
            .or_else(|| txt(&val["endpoint"]["openapi"]))
            .filter(|u| u.starts_with("https://"))
        {
            return Some(url.trim_end_matches('/').to_owned());
        }
    }
    None
}

fn parse_user_info(
    root: &Value,
    plan_val: Option<Value>,
    cached_usage: Option<Value>,
    dedicated_openapi: Option<String>,
) -> Option<QoderLocal> {
    let inner = root.get("userInfo").filter(|v| v.is_object()).unwrap_or(root);
    let token = txt(&inner["token"])
        .or_else(|| txt(&inner["accessToken"]))
        .or_else(|| txt(&inner["authToken"]))
        .or_else(|| txt(&root["token"]))
        .or_else(|| txt(&root["accessToken"]));
    if token.is_none() && cached_usage.is_none() {
        return None;
    }
    let user_id = txt(&inner["id"]).or_else(|| txt(&inner["uid"])).or_else(|| txt(&inner["userId"]));
    let email = txt(&inner["email"]).or_else(|| txt(&root["email"]));
    let login_source = txt(&inner["loginMethod"])
        .or_else(|| txt(&inner["loginSource"]))
        .or_else(|| txt(&root["loginSource"]))
        .or_else(|| txt(&root["loginMethod"]));
    let cached_plan = plan_val.as_ref().and_then(plan_name).or_else(|| plan_name(inner));
    Some(QoderLocal {
        token,
        user_id,
        email,
        login_source,
        dedicated_openapi,
        cached_plan,
        cached_usage,
    })
}

fn openapi_endpoints(spec: &QoderSpec, local: &QoderLocal) -> Vec<String> {
    let src = local.login_source.as_deref().unwrap_or_default();
    if src.eq_ignore_ascii_case("dedicated_qodercn") {
        if let Some(ref url) = local.dedicated_openapi {
            return vec![url.clone()];
        }
    }
    if spec.china || src.eq_ignore_ascii_case("qodercn") {
        return vec!["https://openapi.qoder.com.cn".into()];
    }
    if !src.is_empty() {
        return vec!["https://openapi.qoder.sh".into(), "https://openapi.qoder.com.cn".into()];
    }
    vec![spec.openapi.to_owned(), "https://openapi.qoder.com.cn".into()]
}

fn fetch_local(spec: &QoderSpec, local: &QoderLocal, now_ms: i64) -> Option<AccountQuotaView> {
    let label = local.email.clone().or_else(|| local.user_id.clone());
    if let Some(token) = local.token.as_deref() {
        let client = Client::builder().timeout(Duration::from_secs(8)).build().ok()?;
        let mut last_auth_err = None;
        for base in openapi_endpoints(spec, local) {
            let Ok(resp) = client
                .get(format!("{base}/sash/api/v2/me/usage"))
                .bearer_auth(token)
                .send()
            else {
                continue;
            };
            if matches!(resp.status().as_u16(), 401 | 403) {
                last_auth_err = Some(AccountQuotaView {
                    id: format!("{}:{}", spec.id, label.as_deref().unwrap_or("default")),
                    agent: spec.agent,
                    provider: spec.label.into(),
                    account_label: label.clone(),
                    plan: None,
                    status: QuotaStatus::AuthRequired,
                    windows: Vec::new(),
                    balance: None,
                    balance_currency: None,
                    note: Some(format!("{} sign-in expired.", spec.label)),
                    updated_at_ms: now_ms,
                    reset_credits: None,
                });
                continue;
            }
            if let Ok(body) = resp.json::<Value>() {
                if let Some(mut view) = parse_qoder_usage(spec.agent, spec.id, spec.label, label.clone(), &body, now_ms) {
                    if view.plan.is_none() {
                        view.plan = local.cached_plan.clone();
                    }
                    return Some(view);
                }
            }
        }
        if let Some(err) = last_auth_err {
            return Some(err);
        }
    }
    local
        .cached_usage
        .as_ref()
        .and_then(|u| parse_qoder_usage(spec.agent, spec.id, spec.label, label, u, now_ms))
}

fn fetch_web(spec: &QoderSpec, host: &str, session: &WebSession, now_ms: i64) -> Option<AccountQuotaView> {
    let client = Client::builder().timeout(Duration::from_secs(10)).build().ok()?;
    let origin = format!("https://{host}");
    let resp = client
        .get(format!("{origin}/api/v2/me/usages/big_model_credits"))
        .header("Cookie", &session.cookie)
        .header("User-Agent", &session.user_agent)
        .header("Origin", &origin)
        .header("Referer", format!("{origin}/account/usage"))
        .header("X-Requested-With", "XMLHttpRequest")
        .send()
        .ok()?;
    if matches!(resp.status().as_u16(), 401 | 403) {
        return Some(AccountQuotaView {
            id: format!("{}:web", spec.id),
            agent: spec.agent,
            provider: spec.label.into(),
            account_label: Some(host.into()),
            plan: None,
            status: QuotaStatus::AuthRequired,
            windows: Vec::new(),
            balance: None,
            balance_currency: None,
            note: Some(format!("{} web sign-in expired.", spec.label)),
            updated_at_ms: now_ms,
            reset_credits: None,
        });
    }
    let body: Value = resp.json().ok()?;
    parse_qoder_usage(spec.agent, spec.id, spec.label, Some(host.into()), &body, now_ms)
}
