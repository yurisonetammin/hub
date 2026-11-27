use crate::agents::common::is_local_provider_url;
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, ScanContext, ScanOutput, TrackerState,
};
use crate::protocol::AgentKind;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::Duration;

const OFFICIAL_HOSTS: &[&str] = &[
    "api.anthropic.com", "api.openai.com", "generativelanguage.googleapis.com",
    "api.x.ai", "api.z.ai", "open.bigmodel.cn", "api.kimi.com", "api.kimi.ai",
    "api.moonshot.cn", "api.moonshot.ai", "api.deepseek.com", "api.minimax.io",
    "api.minimaxi.com", "api.minimax.cn", "ark.cn-beijing.volces.com",
    "dashscope.aliyuncs.com", "dashscope-intl.aliyuncs.com",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RelayTarget {
    pub host: String,
    pub origin: String,
    pub api_key: String,
    pub agent: AgentKind,
}

pub fn scan(_ctx: &ScanContext, _tracker: &mut TrackerState) -> ScanOutput {
    ScanOutput::default()
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let targets = discover_relay_targets(ctx);
    if targets.is_empty() { return Vec::new(); }
    let Ok(client) = reqwest::blocking::Client::builder().timeout(Duration::from_secs(6)).build()
    else { return Vec::new() };

    targets
        .iter()
        .filter_map(|t| probe_relay(&client, t, ctx.now_ms))
        .collect()
}

fn discover_relay_targets(ctx: &ScanContext) -> Vec<RelayTarget> {
    let mut targets = Vec::new();
    let mut seen_hosts = HashSet::new();

    if let Ok(key) = std::env::var("OPENROUTER_API_KEY") {
        let key = key.trim();
        if !key.is_empty() && seen_hosts.insert("openrouter.ai".into()) {
            targets.push(RelayTarget {
                host: "openrouter.ai".into(), origin: "https://openrouter.ai".into(),
                api_key: key.to_owned(), agent: AgentKind::OpenCode,
            });
        }
    }

    for home in &ctx.homes {
        if let Some(target) = discover_relay_from_claude_settings(&home.join(".claude/settings.json")) {
            if seen_hosts.insert(target.host.clone()) { targets.push(target); }
        }
        for target in discover_relays_from_codex_toml(&home.join(".codex/config.toml")) {
            if seen_hosts.insert(target.host.clone()) { targets.push(target); }
        }
    }

    for (url_var, key_vars, agent) in [
        ("ANTHROPIC_BASE_URL", &["ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY"][..], AgentKind::ClaudeCode),
        ("OPENAI_BASE_URL", &["OPENAI_API_KEY"][..], AgentKind::Codex),
    ] {
        if let Ok(base_url) = std::env::var(url_var) {
            let key = key_vars
                .iter()
                .find_map(|k| std::env::var(k).ok())
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            if let (Some((host, origin)), Some(api_key)) = (relay_origin(&base_url), key) {
                if seen_hosts.insert(host.clone()) {
                    targets.push(RelayTarget { host, origin, api_key, agent });
                }
            }
        }
    }
    targets
}

pub(crate) fn discover_relay_from_claude_settings(path: &Path) -> Option<RelayTarget> {
    let val: Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    let env = val.get("env")?;
    let (host, origin) = relay_origin(env["ANTHROPIC_BASE_URL"].as_str()?)?;
    let key = env["ANTHROPIC_AUTH_TOKEN"]
        .as_str()
        .or_else(|| env["ANTHROPIC_API_KEY"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    Some(RelayTarget { host, origin, api_key: key.to_owned(), agent: AgentKind::ClaudeCode })
}

pub(crate) fn discover_relays_from_codex_toml(path: &Path) -> Vec<RelayTarget> {
    let Ok(raw) = fs::read_to_string(path) else { return Vec::new() };
    let Ok(doc) = raw.parse::<toml_edit::DocumentMut>() else { return Vec::new() };
    let Some(providers) = doc.get("model_providers").and_then(|v| v.as_table()) else { return Vec::new() };
    let mut out = Vec::new();
    for (_, item) in providers.iter() {
        let Some(tbl) = item.as_table() else { continue };
        let Some(base_url) = tbl.get("base_url").and_then(|v| v.as_str()) else { continue };
        let Some((host, origin)) = relay_origin(base_url) else { continue };
        let key = tbl
            .get("experimental_bearer_token")
            .and_then(|v| v.as_str())
            .map(str::to_owned)
            .or_else(|| tbl.get("env_key").and_then(|v| v.as_str()).and_then(|var| std::env::var(var).ok()))
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        if let Some(api_key) = key {
            out.push(RelayTarget { host, origin, api_key, agent: AgentKind::Codex });
        }
    }
    out
}

pub(crate) fn relay_origin(base_url: &str) -> Option<(String, String)> {
    let parsed = url::Url::parse(base_url.trim()).ok()?;
    if parsed.scheme() != "https" { return None; }
    let host = parsed.host_str()?.to_ascii_lowercase();
    if OFFICIAL_HOSTS.contains(&host.as_str()) || is_local_provider_url(&host) { return None; }
    let host_port = match parsed.port() {
        Some(p) => format!("{host}:{p}"),
        None => host,
    };
    Some((host_port.clone(), format!("https://{host_port}")))
}

fn probe_relay(client: &reqwest::blocking::Client, target: &RelayTarget, now_ms: i64) -> Option<AccountQuotaView> {
    if target.host == "openrouter.ai" {
        let resp = client
            .get("https://openrouter.ai/api/v1/credits")
            .header("Authorization", format!("Bearer {}", target.api_key))
            .send()
            .ok()?;
        if resp.status().as_u16() == 401 {
            return Some(auth_error_view(target, "OpenRouter", now_ms));
        }
        return parse_openrouter_credits(&resp.json::<Value>().ok()?, target.agent, now_ms);
    }

    if let Ok(sr) = client.get(format!("{}/api/status", target.origin)).send() {
        if sr.status().is_success() {
            if let Ok(sj) = sr.json::<Value>() {
                let sd = &sj["data"];
                if sd["quota_per_unit"].as_f64().is_some_and(|v| v > 0.0) {
                    if let Ok(ur) = client
                        .get(format!("{}/api/usage/token/", target.origin))
                        .header("Authorization", format!("Bearer {}", target.api_key))
                        .send()
                    {
                        if ur.status().as_u16() == 401 {
                            return Some(auth_error_view(target, &target.host, now_ms));
                        }
                        if let Ok(uj) = ur.json::<Value>() {
                            if let Some(v) = parse_new_api_balance(sd, &uj, &target.host, target.agent, now_ms) {
                                return Some(v);
                            }
                        }
                    }
                }
            }
        }
    }

    if let Ok(ur) = client
        .get(format!("{}/v1/usage", target.origin))
        .header("Authorization", format!("Bearer {}", target.api_key))
        .send()
    {
        if ur.status().is_success() {
            if let Ok(body) = ur.json::<Value>() {
                return parse_sub2api_usage(&body, &target.host, target.agent, now_ms);
            }
        }
    }
    None
}

fn auth_error_view(target: &RelayTarget, provider: &str, now_ms: i64) -> AccountQuotaView {
    AccountQuotaView {
        id: format!("relay:{}", target.host), agent: target.agent, provider: provider.into(),
        account_label: Some(target.host.clone()), plan: Some("Relay".into()),
        status: QuotaStatus::AuthRequired, windows: Vec::new(), balance: None,
        balance_currency: None, note: Some("Relay API key rejected (401)".into()),
        updated_at_ms: now_ms,
    }
}

pub(crate) fn parse_openrouter_credits(body: &Value, agent: AgentKind, now_ms: i64) -> Option<AccountQuotaView> {
    let data = body.get("data").unwrap_or(body);
    let total = data["total_credits"].as_f64()?;
    let remaining = (total - data["total_usage"].as_f64().unwrap_or(0.0)).max(0.0);
    Some(AccountQuotaView {
        id: "relay:openrouter.ai".into(), agent, provider: "OpenRouter".into(),
        account_label: Some("openrouter.ai".into()), plan: Some("Relay Credits".into()),
        status: QuotaStatus::Ok, windows: Vec::new(), balance: Some(remaining),
        balance_currency: Some("USD".into()), note: None, updated_at_ms: now_ms,
    })
}

pub(crate) fn parse_new_api_balance(
    status_data: &Value, usage_json: &Value, host: &str, agent: AgentKind, now_ms: i64,
) -> Option<AccountQuotaView> {
    let per_unit = status_data["quota_per_unit"].as_f64().filter(|&v| v > 0.0).unwrap_or(500_000.0);
    let data = &usage_json["data"];
    let quota = data["user_quota"]["total_available"].as_f64().or_else(|| {
        (data["unlimited_quota"] != true).then(|| data["total_available"].as_f64()).flatten()
    })?;
    let shown = status_data["quota_display_type"]
        .as_str()
        .map(str::to_ascii_uppercase)
        .unwrap_or_else(|| if status_data["display_in_currency"] == false { "TOKENS".into() } else { "USD".into() });
    let (amount, currency) = match shown.as_str() {
        "CNY" => (quota / per_unit * status_data["usd_exchange_rate"].as_f64().unwrap_or(1.0), "CNY"),
        "USD" => (quota / per_unit, "USD"),
        _ => return None,
    };
    let name = status_data["system_name"]
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty() && n.chars().count() <= 40)
        .unwrap_or(host);
    Some(AccountQuotaView {
        id: format!("relay:{host}"), agent, provider: name.into(),
        account_label: Some(host.into()), plan: Some("New-API".into()),
        status: QuotaStatus::Ok, windows: Vec::new(), balance: Some(amount),
        balance_currency: Some(currency.into()), note: None, updated_at_ms: now_ms,
    })
}

pub(crate) fn parse_sub2api_usage(body: &Value, host: &str, agent: AgentKind, now_ms: i64) -> Option<AccountQuotaView> {
    let amount = body["remaining"]
        .as_f64()
        .or_else(|| body["quota"]["remaining"].as_f64())
        .or_else(|| body["balance"].as_f64())?;
    let currency = body["unit"]
        .as_str()
        .or_else(|| body["quota"]["unit"].as_str())
        .unwrap_or("USD")
        .to_ascii_uppercase();
    Some(AccountQuotaView {
        id: format!("relay:{host}"), agent, provider: host.into(),
        account_label: Some(host.into()), plan: Some("Sub2API".into()),
        status: QuotaStatus::Ok, windows: Vec::new(), balance: Some(amount),
        balance_currency: Some(currency), note: None, updated_at_ms: now_ms,
    })
}
