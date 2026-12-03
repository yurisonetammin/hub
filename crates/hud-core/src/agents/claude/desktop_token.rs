//! Reads Claude Desktop's `oauth:tokenCacheV2` (`config.json`, Electron `safeStorage`)
//! when Claude Code CLI has no credentials on disk, matching upstream `claude/desktop_token.rs`.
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

fn find_best_token(ctx: &ScanContext) -> Option<DesktopSignIn> {
    let mut best: Option<DesktopSignIn> = None;
    for dir in claude_desktop_dirs(ctx) {
        let Ok(raw) = fs::read_to_string(dir.join("config.json")) else { continue; };
        let Ok(cfg) = serde_json::from_str::<Value>(&raw) else { continue; };
        let Some(encoded) = cfg[CACHE_KEY].as_str() else { continue; };
        let Ok(sealed) = STANDARD.decode(encoded.trim()) else { continue; };
        let Ok(plain) = unseal_safe_storage_dir(&dir, "Claude", &sealed) else { continue; };
        let Ok(cache) = serde_json::from_str::<Value>(&plain) else { continue; };
        let Some(map) = cache.as_object() else { continue; };

        for (key, entry) in map {
            let Some((who, scopes)) = key.strip_prefix("acct:").and_then(|s| s.split_once(SERVICE)) else { continue; };
            let Some((account, _)) = who.split_once('|') else { continue; };
            let expires = entry["expiresAt"].as_f64().unwrap_or(0.0) as i64;
            let Some(token) = entry["token"].as_str().filter(|t| !t.is_empty()) else { continue; };
            if !scopes.split(' ').any(|s| s == "user:profile") || expires <= ctx.now_ms + 60_000 {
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
    best
}

pub(super) fn poll_desktop_account(ctx: &ScanContext) -> Option<AccountQuotaView> {
    let sign_in = find_best_token(ctx)?;
    let limits = fetch_oauth_usage(&sign_in.token).ok()?;
    let windows = parse_rate_limits_windows(&limits)?;
    let email = fetch_desktop_email(&sign_in.token);
    let plan = resolve_plan(&sign_in.plan_profile);
    let st = if windows.iter().any(|w| w.used_pct.unwrap_or(0.0) >= 100.0) {
        QuotaStatus::RateLimited
    } else {
        QuotaStatus::Ok
    };
    Some(AccountQuotaView {
        id: format!("claude:{}", sign_in.account),
        agent: AgentKind::ClaudeCode,
        provider: "Anthropic".to_owned(),
        account_label: email.or(Some(sign_in.account)),
        plan,
        status: st,
        windows,
        balance: None,
        balance_currency: None,
        note: None,
        updated_at_ms: ctx.now_ms,
        reset_credits: None,
    })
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
