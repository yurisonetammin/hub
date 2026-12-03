//! ZCode credential decryption (`enc:v1:` and `enc:v2:`) and ZCode 4.0 balance reader.
use crate::agents::common::parse_rfc3339_ms;
use crate::agents::crypto::{aes_256_gcm_open, read_generic_credential};
use crate::agents::cursor::sign_in::decode_jwt_claims;
use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext};
use crate::protocol::AgentKind;
use base64::{engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD}, Engine};
use reqwest::blocking::Client;
use ring::digest::{digest, SHA256};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const BALANCE_URL: &str = "https://zcode.z.ai/api/v1/zcode-plan/billing/balance";
const MAX_CREDS_BYTES: u64 = 1024 * 1024;
const PREFIX_V1: &str = "enc:v1:";
const PREFIX_V2: &str = "enc:v2:";
const KEY_SERVICE: &str = "ZCode Credential Encryption";
const APP_VERSION: &str = "3.17.2";

pub(crate) fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    for creds_path in creds_candidates(ctx) {
        if let Some(view) = read_zcode_account(&creds_path, ctx) {
            return vec![view];
        }
    }
    Vec::new()
}

fn creds_candidates(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = std::env::var_os("ZCODE_DATA_BASE_DIR").filter(|s| !s.is_empty()) {
        out.push(PathBuf::from(dir).join("credentials.json"));
    }
    for home in &ctx.homes {
        let default = home.join(".zcode").join("v2");
        if let Ok(raw) = fs::read(default.join("setting.json")) {
            if let Ok(setting) = serde_json::from_slice::<Value>(&raw) {
                if let Some(custom) = setting["dataBaseDir"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    out.push(PathBuf::from(custom).join("credentials.json"));
                }
            }
        }
        out.push(default.join("credentials.json"));
    }
    out
}

pub(crate) fn key_from_secret(secret: &str) -> [u8; 32] {
    let raw = digest(&SHA256, secret.as_bytes());
    let mut out = [0u8; 32];
    out.copy_from_slice(raw.as_ref());
    out
}

fn fallback_v1_key(creds_path: &Path, ctx: &ScanContext) -> [u8; 32] {
    if let Some(explicit) = std::env::var("ZCODE_CREDENTIAL_SECRET").ok().filter(|s| !s.is_empty()) {
        return key_from_secret(&explicit);
    }
    let platform = match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    };
    let home_dir = creds_path
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .or_else(|| ctx.primary_home.clone())
        .unwrap_or_default();
    let home = home_dir.to_string_lossy();
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .or_else(|_| std::env::var("LOGNAME"))
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| home_dir.file_name().and_then(|n| n.to_str()).map(str::to_owned))
        .unwrap_or_else(|| "unknown".into());
    key_from_secret(&format!("zcode-credential-fallback:{platform}:{home}:{user}"))
}

fn read_os_v2_key(creds_path: &Path) -> Option<[u8; 32]> {
    let account: String = digest(&SHA256, creds_path.to_string_lossy().as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let stored = read_generic_credential(&format!("{KEY_SERVICE}:{account}"))?;
    let bytes = decode_b64url(stored.trim())?;
    bytes.try_into().ok()
}

fn read_env_v2_key(creds_path: &Path) -> Option<[u8; 32]> {
    if let Ok(secret) = std::env::var("ZCODE_CREDENTIAL_SECRET") {
        if !secret.is_empty() {
            return Some(key_from_secret(&secret));
        }
    }
    let file = std::env::var("ZCODE_CREDENTIAL_SECRET_FILE")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| creds_path.with_file_name("credential-secret"));
    let secret = fs::read_to_string(file).ok()?;
    (32..=4096).contains(&secret.len()).then(|| key_from_secret(&secret))
}

pub(crate) fn open_credential_value(raw: &str, creds_path: &Path, ctx: &ScanContext) -> Option<String> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix(PREFIX_V2) {
        let mut parts = rest.splitn(3, ':');
        let (source, print, sealed) = (parts.next()?, parts.next()?, parts.next()?);
        let key = match source {
            "os" => read_os_v2_key(creds_path)?,
            "env" => read_env_v2_key(creds_path)?,
            _ => return None,
        };
        let actual: String = digest(&SHA256, &key).as_ref().iter().map(|b| format!("{b:02x}")).collect();
        if !actual.starts_with(print) {
            return None;
        }
        return open_sealed(sealed, &key);
    }
    if let Some(rest) = trimmed.strip_prefix(PREFIX_V1) {
        let key = fallback_v1_key(creds_path, ctx);
        return open_sealed(rest, &key);
    }
    if trimmed.starts_with("enc:") {
        return None;
    }
    Some(trimmed.to_owned())
}

fn open_sealed(sealed: &str, key: &[u8; 32]) -> Option<String> {
    let mut parts = sealed.split('.');
    let (nonce_b64, tag_b64, ct_b64) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let nonce: [u8; 12] = decode_b64url(nonce_b64)?.try_into().ok()?;
    let tag: [u8; 16] = decode_b64url(tag_b64)?.try_into().ok()?;
    let mut ct_and_tag = decode_b64url(ct_b64)?;
    ct_and_tag.extend_from_slice(&tag);
    let plain = aes_256_gcm_open(key, &nonce, b"", &ct_and_tag)?;
    String::from_utf8(plain).ok()
}

fn decode_b64url(s: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(s).or_else(|_| URL_SAFE.decode(s)).ok()
}

fn extract_email(creds: &Value, creds_path: &Path, ctx: &ScanContext, jwt: &str) -> Option<String> {
    let active = creds["oauth:active_provider"]
        .as_str()
        .and_then(|s| open_credential_value(s, creds_path, ctx));
    let mut keys = Vec::new();
    if let Some(p) = active {
        keys.push(format!("oauth:{p}:user_info"));
    }
    keys.push("oauth:bigmodel:user_info".into());
    keys.push("oauth:zai:user_info".into());
    for k in keys {
        if let Some(raw) = creds[&k].as_str() {
            if let Some(plain) = open_credential_value(raw, creds_path, ctx) {
                if let Ok(info) = serde_json::from_str::<Value>(&plain) {
                    if let Some(mail) = info["email"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        return Some(mail.to_owned());
                    }
                }
            }
        }
    }
    creds["email"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            decode_jwt_claims(jwt)
                .and_then(|c| c["email"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned))
        })
}

fn read_zcode_account(creds_path: &Path, ctx: &ScanContext) -> Option<AccountQuotaView> {
    let meta = fs::metadata(creds_path).ok()?;
    if !meta.is_file() || meta.len() > MAX_CREDS_BYTES {
        return None;
    }
    let creds: Value = serde_json::from_slice(&fs::read(creds_path).ok()?).ok()?;
    let raw_token = creds["zcodejwttoken"].as_str()?.trim();
    if raw_token.is_empty() {
        return None;
    }
    let Some(jwt) = open_credential_value(raw_token, creds_path, ctx).filter(|t| !t.trim().is_empty()) else {
        return Some(AccountQuotaView {
            id: "zcode:encrypted".into(),
            agent: AgentKind::ZCode,
            provider: "ZCode".into(),
            account_label: None,
            plan: None,
            status: QuotaStatus::AuthRequired,
            windows: Vec::new(),
            balance: None,
            balance_currency: None,
            note: Some("ZCode encrypted sign-in could not be unlocked.".into()),
            updated_at_ms: ctx.now_ms,
            reset_credits: None,
        });
    };
    let email = extract_email(&creds, creds_path, ctx, &jwt);
    let client = Client::builder().timeout(Duration::from_secs(8)).build().ok()?;
    let url = format!("{BALANCE_URL}?app_version={APP_VERSION}");
    let resp = client.get(&url).bearer_auth(jwt.trim()).header("Accept", "application/json").send().ok()?;
    if matches!(resp.status().as_u16(), 401 | 403) {
        return Some(AccountQuotaView {
            id: format!("zcode:{}", email.as_deref().unwrap_or("default")),
            agent: AgentKind::ZCode,
            provider: "ZCode".into(),
            account_label: email,
            plan: None,
            status: QuotaStatus::AuthRequired,
            windows: Vec::new(),
            balance: None,
            balance_currency: None,
            note: Some("ZCode sign-in expired; sign in again in ZCode.".into()),
            updated_at_ms: ctx.now_ms,
            reset_credits: None,
        });
    }
    let body: Value = resp.json().ok()?;
    parse_zcode_balance(&body, email, ctx.now_ms)
}

fn num(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|n| n.is_finite() && *n >= 0.0)
}

fn parse_reset(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_i64().filter(|&at| at > 0).map(|at| if at > 10_000_000_000 { at } else { at * 1000 }),
        Value::String(s) => s.trim().parse::<i64>().ok().filter(|&at| at > 0)
            .map(|at| if at > 10_000_000_000 { at } else { at * 1000 })
            .or_else(|| parse_rfc3339_ms(s.trim())),
        _ => None,
    }
}

pub(crate) fn parse_zcode_balance(root: &Value, email: Option<String>, now_ms: i64) -> Option<AccountQuotaView> {
    if root["success"] == false {
        return None;
    }
    let data = root.get("data").filter(|d| d.is_object()).unwrap_or(root);
    let plans = data["plans"].as_array().map(Vec::as_slice).unwrap_or_default();
    let active = plans.iter().find(|p| p["status"] == "active").or_else(|| plans.first());
    let plan = active
        .and_then(|p| p["name"].as_str().or_else(|| p["plan_name"].as_str()).or_else(|| p["plan_id"].as_str()))
        .map(str::to_owned);
    let balance = num(data.get("balance")).or_else(|| num(data.get("remaining_credits")));
    let mut windows = Vec::new();
    for item in data["balances"].as_array().map(Vec::as_slice).unwrap_or_default() {
        let Some(total) = num(item.get("total_units").or_else(|| item.get("total_balance")).or_else(|| item.get("total"))).filter(|&t| t > 0.0) else { continue };
        let used = num(item.get("used_units").or_else(|| item.get("used_balance")).or_else(|| item.get("used")))
            .or_else(|| num(item.get("remaining_units").or_else(|| item.get("available_units")).or_else(|| item.get("remaining_balance"))).map(|rem| (total - rem).max(0.0)))
            .unwrap_or(0.0);
        let pct = (used / total * 100.0).clamp(0.0, 100.0);
        let title = item["name"].as_str().or_else(|| item["cycle_type"].as_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Plan balance");
        windows.push(QuotaWindow {
            label: title.to_owned(), used_pct: Some(pct), remaining_pct: Some((100.0 - pct).clamp(0.0, 100.0)),
            used: Some(used), limit: Some(total), unit: Some("units".into()),
            resets_at_ms: parse_reset(item.get("period_end").or_else(|| item.get("expires_at")).or_else(|| item.get("next_reset_time"))),
        });
    }
    if windows.is_empty() {
        if let (Some(used), Some(total)) = (num(active.and_then(|p| p.get("used"))), num(active.and_then(|p| p.get("total"))).filter(|&t| t > 0.0)) {
            let pct = (used / total * 100.0).clamp(0.0, 100.0);
            windows.push(QuotaWindow {
                label: "Plan quota".into(), used_pct: Some(pct), remaining_pct: Some((100.0 - pct).clamp(0.0, 100.0)),
                used: Some(used), limit: Some(total), unit: Some("credits".into()), resets_at_ms: None,
            });
        }
    }
    if plan.is_none() && balance.is_none() && windows.is_empty() { return None; }
    Some(AccountQuotaView {
        id: format!("zcode:{}", email.as_deref().unwrap_or("default")),
        agent: AgentKind::ZCode, provider: "ZCode".into(), account_label: email, plan,
        status: QuotaStatus::Ok, windows, balance, balance_currency: balance.map(|_| "CNY".into()),
        note: None, updated_at_ms: now_ms, reset_credits: None,
    })
}
