use crate::agents::common::parse_rfc3339_ms;
use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext};
use crate::protocol::AgentKind;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Under 60 s, Claude Code's own `cachedUsageUtilization` is considered fresh.
pub const FRESH_MS: i64 = 60_000;
/// Up to 30 days, a stale cached record can still be shown as fallback.
pub const KEPT_MS: i64 = 30 * 86_400_000;

const FAMILIES: [&str; 5] = ["opus", "sonnet", "haiku", "fable", "mythos"];
const OAUTH_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";

/// Parsed `cachedUsageUtilization` record from `.claude.json`.
#[derive(Debug, Clone)]
pub struct CachedUsageRecord<'a> {
    pub fetched_ms: i64,
    pub utilization: &'a Value,
}

impl CachedUsageRecord<'_> {
    pub fn age_ms(&self, now_ms: i64) -> i64 {
        now_ms - self.fetched_ms
    }

    pub fn is_fresh(&self, now_ms: i64) -> bool {
        let age = self.age_ms(now_ms);
        (0..FRESH_MS).contains(&age)
    }
}

/// Reads `cachedUsageUtilization` only if it matches `oauthAccount.accountUuid`
/// and is between 0 ms and 30 days old.
pub fn read_cached_usage(config: &Value, now_ms: i64) -> Option<CachedUsageRecord<'_>> {
    let record = &config["cachedUsageUtilization"];
    let account = config["oauthAccount"]["accountUuid"]
        .as_str()
        .filter(|s| !s.is_empty())?;
    if record["accountUuid"].as_str() != Some(account) || !record["utilization"].is_object() {
        return None;
    }
    let fetched_ms = record["fetchedAtMs"]
        .as_f64()
        .filter(|ms| ms.is_finite() && *ms > 0.0)? as i64;
    let rec = CachedUsageRecord {
        fetched_ms,
        utilization: &record["utilization"],
    };
    (0..KEPT_MS).contains(&rec.age_ms(now_ms)).then_some(rec)
}

/// Resolves plan tier (`pro`, `max`, `max_5x`, `max_20x`, `team`, `enterprise`)
/// from Claude Code's `oauthAccount` profile.
pub fn resolve_plan(profile: &Value) -> Option<String> {
    let tier = profile["userRateLimitTier"]
        .as_str()
        .or_else(|| profile["organizationRateLimitTier"].as_str());
    let base = match profile["organizationType"].as_str() {
        Some("claude_max") => Some("max"),
        Some("claude_pro") => Some("pro"),
        Some("claude_team") => Some("team"),
        Some("claude_enterprise") => Some("enterprise"),
        _ => tier.and_then(|t| {
            ["max", "pro", "team", "enterprise"]
                .into_iter()
                .find(|p| t.contains(p))
        }),
    }?;
    let refined = if base == "max" {
        match tier {
            Some("default_claude_max_5x") => "max_5x",
            Some("default_claude_max_20x") => "max_20x",
            _ => base,
        }
    } else {
        base
    };
    Some(refined.to_string())
}

fn model_family(model: &str) -> Option<&'static str> {
    model
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find_map(|word| FAMILIES.into_iter().find(|f| *f == word))
}

/// Parses Claude's `rate_limits` / `utilization` object into HUD `QuotaWindow`s:
/// 5-hour session window, 7-day all-models window, and per-family weekly windows.
pub fn parse_rate_limits_windows(limits: &Value) -> Option<Vec<QuotaWindow>> {
    let parse_one = |obj: &Value, key: &str| -> Option<(f64, Option<i64>)> {
        let pct = obj[key].as_f64().filter(|p| p.is_finite() && *p >= 0.0)?;
        let resets_at_ms = obj["resets_at"].as_str().and_then(parse_rfc3339_ms);
        Some((pct.clamp(0.0, 100.0), resets_at_ms))
    };

    let five_hour = parse_one(&limits["five_hour"], "utilization");
    let seven_day = parse_one(&limits["seven_day"], "utilization");
    if five_hour.is_none() && seven_day.is_none() {
        return None;
    }

    let mut families: BTreeMap<String, (f64, Option<i64>)> = BTreeMap::new();
    for fam in FAMILIES {
        let key = format!("seven_day_{fam}");
        if let Some(found) = parse_one(&limits[key.as_str()], "utilization") {
            families.insert(fam.to_string(), found);
        }
    }
    for entry in limits["limits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["kind"] == "weekly_scoped")
    {
        let model = &entry["scope"]["model"];
        let name = model["display_name"]
            .as_str()
            .or_else(|| model["id"].as_str());
        let Some(fam_key) = name
            .and_then(model_family)
            .map(str::to_string)
            .or_else(|| model["display_name"].as_str().map(str::to_lowercase))
        else {
            continue;
        };
        if let Some(found) = parse_one(entry, "percent") {
            families.insert(fam_key, found);
        }
    }

    let mut rows = Vec::new();
    if let Some((pct, resets_at_ms)) = five_hour {
        rows.push(make_window("5h Session", pct, resets_at_ms));
    }
    if let Some((pct, resets_at_ms)) = seven_day {
        rows.push(make_window("7d All Models", pct, resets_at_ms));
    }
    for (fam, (pct, resets_at_ms)) in families {
        let mut chars = fam.chars();
        let cap = chars
            .next()
            .map(|c| c.to_uppercase().chain(chars).collect::<String>())
            .unwrap_or(fam);
        rows.push(make_window(&format!("7d {cap}"), pct, resets_at_ms));
    }
    Some(rows)
}

fn make_window(label: &str, used_pct: f64, resets_at_ms: Option<i64>) -> QuotaWindow {
    QuotaWindow {
        label: label.to_string(),
        used_pct: Some(used_pct),
        remaining_pct: Some((100.0 - used_pct).max(0.0)),
        used: None,
        limit: None,
        unit: Some("%".to_string()),
        resets_at_ms,
    }
}

/// Builds an `AccountQuotaView` from a parsed `.claude.json` and optional live OAuth usage JSON.
pub fn build_account_quota(
    config_dir: &Path,
    config: &Value,
    live_usage: Option<&Value>,
    now_ms: i64,
    note: Option<String>,
) -> Option<AccountQuotaView> {
    let profile = &config["oauthAccount"];
    let account_uuid = profile["accountUuid"]
        .as_str()
        .filter(|s| !s.is_empty());
    let email = profile["emailAddress"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let plan = resolve_plan(profile);

    let live_windows = live_usage.and_then(parse_rate_limits_windows);
    let cached = read_cached_usage(config, now_ms);
    let cached_windows = cached
        .as_ref()
        .and_then(|rec| parse_rate_limits_windows(rec.utilization));

    let (windows, status, final_note, updated_at_ms) = if let Some(w) = live_windows {
        let st = if w.iter().any(|x| x.used_pct.unwrap_or(0.0) >= 100.0) {
            QuotaStatus::RateLimited
        } else {
            QuotaStatus::Ok
        };
        (w, st, note, now_ms)
    } else if let Some(w) = cached_windows {
        let rec = cached.unwrap();
        let st = if w.iter().any(|x| x.used_pct.unwrap_or(0.0) >= 100.0) {
            QuotaStatus::RateLimited
        } else {
            QuotaStatus::Ok
        };
        let n = note.or_else(|| {
            (!rec.is_fresh(now_ms)).then(|| format!("Cached usage ({}m ago)", rec.age_ms(now_ms) / 60_000))
        });
        (w, st, n, rec.fetched_ms)
    } else if account_uuid.is_some() || email.is_some() {
        (Vec::new(), QuotaStatus::Unavailable, note, now_ms)
    } else {
        return None;
    };

    let id = match account_uuid {
        Some(uid) => format!("claude:{uid}"),
        None => format!("claude:{}", config_dir.display()),
    };

    Some(AccountQuotaView {
        id,
        agent: AgentKind::ClaudeCode,
        provider: "Anthropic".to_string(),
        account_label: email.or_else(|| account_uuid.map(str::to_string)),
        plan,
        status,
        windows,
        balance: None,
        balance_currency: None,
        note: final_note,
        updated_at_ms, reset_credits: None,
    })
}

fn global_claude_json(config_dir: &Path, home: Option<&Path>) -> PathBuf {
    let in_dir = config_dir.join(".claude.json");
    if in_dir.is_file() {
        return in_dir;
    }
    if let Some(h) = home {
        let in_home = h.join(".claude.json");
        if in_home.is_file() {
            return in_home;
        }
    }
    in_dir
}

fn read_oauth_access_token(config_dir: &Path) -> Option<String> {
    let creds_path = config_dir.join(".credentials.json");
    let raw = fs::read_to_string(creds_path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    val["claudeAiOauth"]["accessToken"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub(crate) fn fetch_oauth_usage(token: &str) -> Result<Value, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| format!("http client: {e}"))?;
    let resp = client
        .get(OAUTH_USAGE_URL)
        .header("Authorization", format!("Bearer {token}"))
        .header("anthropic-beta", "oauth-2025-04-20")
        .header("Accept", "application/json")
        .send()
        .map_err(|e| format!("oauth usage request failed: {e}"))?;
    if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
        return Err("auth_required".to_string());
    }
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    resp.json::<Value>()
        .map_err(|e| format!("invalid json: {e}"))
}

/// Polls Claude Code quotas across all discovered config dirs (`CLAUDE_CONFIG_DIR` + homes).
pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let config_dirs = super::discover_config_dirs(ctx);
    let mut results = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();

    for (config_dir, home) in config_dirs {
        let cfg_path = global_claude_json(&config_dir, home.as_deref());
        let config = fs::read_to_string(&cfg_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .unwrap_or(Value::Null);

        let cached_fresh = read_cached_usage(&config, ctx.now_ms)
            .is_some_and(|rec| rec.is_fresh(ctx.now_ms));

        let (live_usage, note) = if cached_fresh {
            (None, None)
        } else if let Some(token) = read_oauth_access_token(&config_dir) {
            match fetch_oauth_usage(&token) {
                Ok(val) => (Some(val), None),
                Err(err) => (None, Some(err)),
            }
        } else {
            (None, None)
        };

        if let Some(view) = build_account_quota(
            &config_dir,
            &config,
            live_usage.as_ref(),
            ctx.now_ms,
            note,
        ) {
            if seen_ids.insert(view.id.clone()) {
                results.push(view);
            }
        }
    }
    if results.iter().all(|v| v.windows.is_empty()) {
        if let Some(desktop) = super::desktop_token::poll_desktop_account(ctx) {
            results.retain(|v| v.id != desktop.id && !v.windows.is_empty());
            results.push(desktop);
        }
    }
    results
}
