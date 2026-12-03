use crate::agents::common::parse_rfc3339_ms;
use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext};
use crate::protocol::AgentKind;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const OPENCODE_GO_USAGE_URL: &str = "https://opencode.ai/zen/go/v1/usage";

fn is_valid_key(key: &str) -> bool {
    let t = key.trim();
    !t.is_empty() && !t.starts_with('!') && !t.bytes().any(|b| matches!(b, 0 | b'\r' | b'\n'))
}

fn read_json_or_json5(path: &Path) -> Option<Value> {
    let raw = fs::read_to_string(path).ok()?;
    if raw.len() > 1024 * 1024 {
        return None;
    }
    json5::from_str::<Value>(&raw)
        .or_else(|_| serde_json::from_str::<Value>(&raw))
        .ok()
}

/// Discovers configured OpenCode Go API keys from `OPENCODE_GO_API_KEY` env var
/// and OpenCode's `auth.json` + `opencode.json`/`opencode.jsonc`.
pub fn discover_go_keys(ctx: &ScanContext) -> Vec<String> {
    let mut keys = Vec::new();
    let mut seen = HashSet::new();

    if let Ok(env_key) = std::env::var("OPENCODE_GO_API_KEY") {
        let k = env_key.trim().to_string();
        if is_valid_key(&k) && seen.insert(k.clone()) {
            keys.push(k);
        }
    }

    for (data_dir, config_dir) in opencode_dir_pairs(ctx) {
        let auth = read_json_or_json5(&data_dir.join("auth.json")).unwrap_or(Value::Null);
        let configs: Vec<Value> = [
            config_dir.join("opencode.json"),
            config_dir.join("opencode.jsonc"),
        ]
        .into_iter()
        .filter_map(|p| read_json_or_json5(&p))
        .collect();

        for (provider_id, val) in auth.as_object().into_iter().flatten() {
            if val["type"].as_str() != Some("api") {
                continue;
            }
            let base_url = configs
                .iter()
                .rev()
                .find_map(|c| c["provider"][provider_id]["options"]["baseURL"].as_str());
            let is_go = provider_id == "opencode-go"
                || base_url.is_some_and(|u| u.to_ascii_lowercase().contains("opencode.ai/zen/go"));
            if !is_go {
                continue;
            }
            if let Some(k) = val["key"].as_str().map(str::trim).filter(|s| is_valid_key(s)) {
                if seen.insert(k.to_string()) {
                    keys.push(k.to_string());
                }
            }
        }
    }
    keys
}

fn opencode_dir_pairs(ctx: &ScanContext) -> Vec<(PathBuf, PathBuf)> {
    let mut pairs = Vec::new();
    if let (Ok(data), Ok(cfg)) = (std::env::var("XDG_DATA_HOME"), std::env::var("XDG_CONFIG_HOME")) {
        pairs.push((PathBuf::from(data).join("opencode"), PathBuf::from(cfg).join("opencode")));
    }
    for home in &ctx.homes {
        pairs.push((
            home.join(".local").join("share").join("opencode"),
            home.join(".config").join("opencode"),
        ));
    }
    if let Some(appdata) = &ctx.appdata {
        pairs.push((appdata.join("opencode"), appdata.join("opencode")));
    }
    pairs
}

/// Parses the JSON returned by `https://opencode.ai/zen/go/v1/usage` into an `AccountQuotaView`.
pub fn parse_opencode_go_usage(root: &Value, key_fingerprint: &str, now_ms: i64) -> Option<AccountQuotaView> {
    let usage = root.get("usage").filter(|u| u.is_object())?;
    let mut windows = Vec::new();
    for (field, label) in [
        ("rolling", "5-hour limit"),
        ("weekly", "Weekly limit"),
        ("monthly", "Monthly limit"),
    ] {
        let obj = &usage[field];
        if obj.is_null() {
            continue;
        }
        let pct = obj["percent"]
            .as_f64()
            .or_else(|| obj["percent"].as_str().and_then(|s| s.parse().ok()))
            .filter(|n| n.is_finite() && *n >= 0.0)?
            .clamp(0.0, 100.0);
        let resets_at_ms = obj["resetsAt"].as_str().and_then(parse_rfc3339_ms);
        windows.push(QuotaWindow {
            label: label.to_string(),
            used_pct: Some(pct),
            remaining_pct: Some((100.0 - pct).max(0.0)),
            used: None,
            limit: None,
            unit: Some("%".to_string()),
            resets_at_ms,
        });
    }
    if windows.is_empty() {
        return None;
    }

    let status = if windows.iter().any(|w| w.used_pct.unwrap_or(0.0) >= 100.0) {
        QuotaStatus::RateLimited
    } else {
        QuotaStatus::Ok
    };
    let plan = root["data"]["planName"]
        .as_str()
        .or_else(|| root["plan"].as_str())
        .map(str::to_string)
        .or_else(|| Some("OpenCode Go".to_string()));

    Some(AccountQuotaView {
        id: format!("opencode-go:{key_fingerprint}"),
        agent: AgentKind::OpenCode,
        provider: "OpenCode Go".to_string(),
        account_label: plan.clone(),
        plan,
        status,
        windows,
        balance: None,
        balance_currency: None,
        note: None,
        updated_at_ms: now_ms, reset_credits: None,
    })
}

fn key_hash(key: &str) -> String {
    let mut h = Sha256::new();
    h.update(key.as_bytes());
    format!("{:x}", h.finalize())[..12].to_string()
}

fn fetch_opencode_go(key: &str) -> Result<Value, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("http client: {e}"))?;
    let resp = client
        .get(OPENCODE_GO_USAGE_URL)
        .header("Authorization", format!("Bearer {key}"))
        .header("Accept", "application/json")
        .send()
        .map_err(|e| format!("OpenCode Go unreachable: {e}"))?;
    if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
        return Err("auth_required".to_string());
    }
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    resp.json::<Value>().map_err(|e| format!("invalid json: {e}"))
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let keys = discover_go_keys(ctx);
    let mut results = Vec::new();
    for key in keys {
        let fp = key_hash(&key);
        match fetch_opencode_go(&key) {
            Ok(val) => {
                if let Some(view) = parse_opencode_go_usage(&val, &fp, ctx.now_ms) {
                    results.push(view);
                }
            }
            Err(err) => {
                let status = if err == "auth_required" {
                    QuotaStatus::AuthRequired
                } else {
                    QuotaStatus::Unavailable
                };
                results.push(AccountQuotaView {
                    id: format!("opencode-go:{fp}"),
                    agent: AgentKind::OpenCode,
                    provider: "OpenCode Go".to_string(),
                    account_label: Some("OpenCode Go".to_string()),
                    plan: Some("OpenCode Go".to_string()),
                    status,
                    windows: Vec::new(),
                    balance: None,
                    balance_currency: None,
                    note: Some(err),
                    updated_at_ms: ctx.now_ms, reset_credits: None,
                });
            }
        }
    }
    results
}
