//! Reads Claude Desktop's `oauth:tokenCacheV2` (`config.json`, Electron `safeStorage`)
//! independently of the Claude Code CLI sign-in.
use super::account::{fetch_oauth_usage, parse_rate_limits_windows, resolve_plan};
use crate::agents::crypto::unseal_safe_storage_dir;
use crate::agents::types::{AccountQuotaView, QuotaStatus, ScanContext};
use crate::protocol::AgentKind;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

const CACHE_KEY: &str = "oauth:tokenCacheV2";
const SERVICE: &str = ":https://api.anthropic.com:";
const PROFILE_URL: &str = "https://api.anthropic.com/api/oauth/profile";

fn claude_desktop_dirs(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(ref appdata) = ctx.appdata {
        dirs.push(appdata.join("Claude"));
    }
    if let Some(ref local) = ctx.local_appdata {
        if let Ok(entries) = fs::read_dir(local.join("Packages")) {
            for entry in entries.flatten() {
                if entry.file_name().to_str().is_some_and(|n| n.starts_with("Claude_")) {
                    dirs.push(entry.path().join("LocalCache/Roaming/Claude"));
                }
            }
        }
        let moved = local.join("Claude-Data");
        if let Ok(entries) = fs::read_dir(&moved) {
            for entry in entries.flatten() {
                dirs.push(entry.path());
            }
        }
        dirs.push(moved);
    }
    dirs.retain(|d| d.is_dir());
    dirs
}

struct DesktopSignIn {
    account: String,
    token: String,
    profiled: i64,
    expires: i64,
    plan_profile: Value,
}

fn read_cache(dir: &std::path::Path) -> Result<Option<Value>, &'static str> {
    let raw = match fs::read_to_string(dir.join("config.json")) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Claude Desktop's account cache could not be read."),
    };
    let cfg: Value = serde_json::from_str(&raw).map_err(|_| "Claude Desktop's account cache is being written or is invalid.")?;
    let Some(encoded) = cfg[CACHE_KEY].as_str() else { return Ok(None); };
    let unreadable = "Claude Desktop's account cache could not be decrypted for this Windows user.";
    let sealed = STANDARD.decode(encoded.trim()).map_err(|_| unreadable)?;
    let plain = unseal_safe_storage_dir(dir, "Claude", &sealed).map_err(|_| unreadable)?;
    serde_json::from_str(&plain).map(Some).map_err(|_| "Claude Desktop's account cache uses an unknown format.")
}

fn find_best_token(ctx: &ScanContext) -> Result<Option<DesktopSignIn>, (QuotaStatus, &'static str)> {
    let mut best: Option<DesktopSignIn> = None;
    let mut unread = None;
    let mut expired = false;
    for dir in claude_desktop_dirs(ctx) {
        let cache = match read_cache(&dir) {
            Ok(Some(cache)) => cache,
            Ok(None) => continue,
            Err(reason) => { unread = Some(reason); continue; }
        };
        let Some(map) = cache.as_object() else { continue; };

        for (key, entry) in map {
            let Some((who, scopes)) = key.strip_prefix("acct:").and_then(|s| s.split_once(SERVICE)) else { continue; };
            let Some((account, _)) = who.split_once('|') else { continue; };
            let expires = entry["expiresAt"].as_f64().unwrap_or(0.0) as i64;
            let Some(token) = entry["token"].as_str().filter(|t| !t.is_empty()) else { continue; };
            if !scopes.split(' ').any(|s| s == "user:profile") { continue; }
            if expires <= ctx.now_ms + 60_000 {
                expired = true;
                continue;
            }
            let cand = DesktopSignIn {
                account: account.to_owned(),
                token: token.to_owned(),
                profiled: entry["profileReadAt"].as_f64().unwrap_or(0.0) as i64,
                expires,
                plan_profile: json!({
                    "organizationType": entry["subscriptionType"].as_str().map(|p| format!("claude_{p}")),
                    "organizationRateLimitTier": entry["rateLimitTier"],
                }),
            };
            let take = best.as_ref().is_none_or(|b| (cand.profiled, cand.expires) > (b.profiled, b.expires));
            if take {
                best = Some(cand);
            }
        }
    }
    if best.is_some() { return Ok(best); }
    if expired { return Err((QuotaStatus::AuthRequired, "Open Claude Desktop to refresh its expired sign-in.")); }
    if let Some(reason) = unread { return Err((QuotaStatus::Unavailable, reason)); }
    Ok(None)
}

pub(super) fn poll_desktop_account(ctx: &ScanContext) -> Option<AccountQuotaView> {
    let mut view = AccountQuotaView {
        id: "claude-desktop:local".to_owned(),
        agent: AgentKind::ClaudeCode,
        provider: "Claude Desktop".to_owned(),
        account_label: None,
        plan: None,
        status: QuotaStatus::Unavailable,
        windows: vec![],
        balance: None,
        balance_currency: None,
        note: None,
        updated_at_ms: ctx.now_ms,
        reset_credits: None,
    };
    let sign_in = match find_best_token(ctx) {
        Ok(Some(token)) => token,
        Ok(None) => return None,
        Err((status, note)) => {
            view.status = status;
            view.note = Some(note.into());
            return Some(view);
        }
    };
    view.id = format!("claude-desktop:{}", sign_in.account);
    view.plan = resolve_plan(&sign_in.plan_profile);
    match fetch_oauth_usage(&sign_in.token) {
        Ok(limits) => {
            view.windows = parse_rate_limits_windows(&limits).unwrap_or_default();
            if view.windows.is_empty() {
                view.note = Some("Claude Desktop did not report quota windows for this plan.".into());
            } else {
                view.status = if view.windows.iter().any(|w| w.used_pct.unwrap_or(0.0) >= 100.0) {
                    QuotaStatus::RateLimited
                } else { QuotaStatus::Ok };
            }
            view.account_label = fetch_desktop_email(&sign_in.token);
        }
        Err(error) if error == "auth_required" => {
            view.status = QuotaStatus::AuthRequired;
            view.note = Some("Open Claude Desktop to renew its sign-in.".into());
        }
        Err(error) => view.note = Some(error),
    }
    view.account_label = view.account_label.or(Some(sign_in.account));
    Some(view)
}

fn fetch_desktop_email(token: &str) -> Option<String> {
    let client = reqwest::blocking::Client::builder().timeout(Duration::from_secs(6)).build().ok()?;
    let resp = client
        .get(PROFILE_URL)
        .header("Authorization", format!("Bearer {token}"))
        .header("anthropic-beta", "oauth-2025-04-20")
        .header("Accept", "application/json")
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    val["account"]["email"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}
