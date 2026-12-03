use crate::agents::types::{
    AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext, ScanOutput, TrackerState,
};
use crate::protocol::AgentKind;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Global,
    China,
}

impl Region {
    fn of_url(url: &str) -> Option<Self> {
        let host = url::Url::parse(url).ok()?.host_str()?.to_ascii_lowercase();
        match host.as_str() {
            "api.minimax.io" | "www.minimax.io" => Some(Self::Global),
            "api.minimax.cn" | "www.minimax.cn" | "api.minimaxi.com" | "www.minimaxi.com" => {
                Some(Self::China)
            }
            _ => None,
        }
    }

    fn endpoints(self) -> [&'static str; 2] {
        match self {
            Self::Global => [
                "https://www.minimax.io/v1/token_plan/remains",
                "https://api.minimax.io/v1/api/openplatform/coding_plan/remains",
            ],
            Self::China => [
                "https://www.minimax.cn/v1/token_plan/remains",
                "https://api.minimaxi.com/v1/api/openplatform/coding_plan/remains",
            ],
        }
    }
}

fn usable_plan_key(raw: &str) -> Option<String> {
    let k = raw.trim();
    (!k.is_empty()
        && !k.starts_with('!')
        && !k.starts_with("sk-api-")
        && !k.bytes().any(|b| matches!(b, 0 | b'\r' | b'\n')))
    .then(|| k.to_string())
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| {
            let t = v.as_str()?.trim();
            t.strip_suffix('%').unwrap_or(t).trim().parse().ok()
        })
        .filter(|n: &f64| n.is_finite())
}

fn instant_ms(v: &Value) -> Option<i64> {
    let raw = num(v)?;
    if raw > 1e12 { Some(raw as i64) } else if raw > 1e9 { Some((raw * 1000.0) as i64) } else { None }
}

fn make_view(
    id: String,
    agent: AgentKind,
    provider: &str,
    plan: Option<String>,
    status: QuotaStatus,
    windows: Vec<QuotaWindow>,
    note: Option<String>,
    updated_at_ms: i64,
) -> AccountQuotaView {
    AccountQuotaView {
        id, agent, provider: provider.to_string(), account_label: plan.clone(), plan,
        status, windows, balance: None, balance_currency: None, note, updated_at_ms, reset_credits: None,
    }
}

/// Parses MiniMax `token_plan/remains` or `coding_plan/remains` JSON into `AccountQuotaView`.
pub fn parse_minimax_remains(
    root: &Value,
    agent: AgentKind,
    account_id: &str,
    now_ms: i64,
) -> Option<AccountQuotaView> {
    let data = if root["data"].is_object() { &root["data"] } else { root };
    let base = if data["base_resp"].is_object() { &data["base_resp"] } else { &root["base_resp"] };
    if let Some(code) = num(&base["status_code"]).filter(|c| *c != 0.0) {
        let msg = base["status_msg"].as_str().unwrap_or("");
        let lower = msg.to_ascii_lowercase();
        let st = if code == 1004.0 || lower.contains("invalid api key") || lower.contains("login") {
            QuotaStatus::AuthRequired
        } else {
            QuotaStatus::Unavailable
        };
        let note = if msg.is_empty() { format!("status_code {code}") } else { msg.to_string() };
        return Some(make_view(account_id.into(), agent, "MiniMax", None, st, vec![], Some(note), now_ms));
    }

    let remains = data["model_remains"].as_array().filter(|a| !a.is_empty())?;
    let plan = [
        &data["current_subscribe_title"],
        &data["plan_name"],
        &data["combo_title"],
        &data["current_plan_title"],
        &data["current_combo_card"]["title"],
    ]
    .into_iter()
    .filter_map(|v| v.as_str().map(str::trim))
    .find(|s| !s.is_empty())
    .map(str::to_string);

    let mut windows = Vec::new();
    for item in remains {
        let Some(model) = item["model_name"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let lower = model.to_ascii_lowercase();
        let is_text = lower == "general" || lower.contains("minimax-m") || lower.starts_with("m2.");
        for (prefix, end_k, rem_k, lbl, default_secs) in [
            ("current_interval", "end_time", "remains_time", "5h", 18_000.0),
            ("current_weekly", "weekly_end_time", "weekly_remains_time", "Weekly", 604_800.0),
        ] {
            let total = num(&item[format!("{prefix}_total_count")]);
            let left = num(&item[format!("{prefix}_usage_count")]);
            let rem_pct = num(&item[format!("{prefix}_remaining_percent")]).or_else(|| {
                let u = num(&item[format!("{prefix}_used_percent")]).filter(|x| *x >= 0.0)?;
                let lim = num(&item[format!("{prefix}_total_percent")]).filter(|x| *x > 0.0).unwrap_or(100.0);
                Some((100.0 - u / lim * 100.0).clamp(0.0, 100.0))
            });
            let (used_pct, used_cnt, limit_cnt) = match (rem_pct, total.filter(|t| *t > 0.0).zip(left)) {
                (Some(r), _) => ((100.0 - r).clamp(0.0, 100.0), None, None),
                (None, Some((tot, rem))) => {
                    let used = (tot - rem).max(0.0);
                    ((used / tot * 100.0).clamp(0.0, 100.0), Some(used), Some(tot))
                }
                (None, None) => continue,
            };
            let resets_at_ms = instant_ms(&item[end_k]).filter(|t| *t > now_ms).or_else(|| {
                let rem = num(&item[rem_k]).filter(|n| *n > 0.0)?;
                let secs = if rem > default_secs { rem / 1000.0 } else { rem };
                Some(now_ms + (secs * 1000.0) as i64)
            });
            windows.push(QuotaWindow {
                label: if is_text { format!("{lbl} window") } else { format!("{model} · {lbl}") },
                used_pct: Some(used_pct),
                remaining_pct: Some((100.0 - used_pct).max(0.0)),
                used: used_cnt,
                limit: limit_cnt,
                unit: Some(if limit_cnt.is_some() { "prompts" } else { "%" }.to_string()),
                resets_at_ms,
            });
        }
    }
    let st = if windows.iter().any(|w| w.used_pct.unwrap_or(0.0) >= 100.0) {
        QuotaStatus::RateLimited
    } else if windows.is_empty() {
        QuotaStatus::Unavailable
    } else {
        QuotaStatus::Ok
    };
    Some(make_view(account_id.into(), agent, "MiniMax", plan, st, windows, None, now_ms))
}

fn discover_plan_keys(ctx: &ScanContext) -> Vec<(String, Option<Region>)> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |raw: &str, region: Option<Region>| {
        if let Some(k) = usable_plan_key(raw) {
            if seen.insert(k.clone()) {
                out.push((k, region));
            }
        }
    };
    for (var, reg) in [
        ("MINIMAX_CODING_API_KEY", None),
        ("MINIMAX_API_KEY", None),
        ("MINIMAX_CN_API_KEY", Some(Region::China)),
    ] {
        if let Ok(val) = std::env::var(var) {
            push(&val, reg);
        }
    }
    for home in &ctx.homes {
        for name in ["settings.local.json", "settings.json"] {
            if let Ok(v) = fs::read_to_string(home.join(".claude").join(name))
                .and_then(|s| serde_json::from_str::<Value>(&s).map_err(std::io::Error::other))
            {
                if let Some(reg) = v["env"]["ANTHROPIC_BASE_URL"].as_str().and_then(Region::of_url) {
                    if let Some(k) = v["env"]["ANTHROPIC_AUTH_TOKEN"]
                        .as_str()
                        .or_else(|| v["env"]["ANTHROPIC_API_KEY"].as_str())
                    {
                        push(k, Some(reg));
                    }
                }
            }
        }
        let oc = home.join(".local").join("share").join("opencode").join("auth.json");
        if let Ok(v) = fs::read_to_string(&oc)
            .and_then(|s| serde_json::from_str::<Value>(&s).map_err(std::io::Error::other))
        {
            for (id, entry) in v.as_object().into_iter().flatten() {
                if entry["type"] != "api" {
                    continue;
                }
                let reg = match id.as_str() {
                    "minimax" | "minimax-coding-plan" => Some(Region::Global),
                    "minimax-cn" | "minimax-cn-coding-plan" => Some(Region::China),
                    _ => None,
                };
                if let (Some(reg), Some(k)) = (reg, entry["key"].as_str()) {
                    push(k, Some(reg));
                }
            }
        }
    }
    out
}

fn fetch_remains(key: &str, region: Option<Region>) -> Option<Value> {
    let client = reqwest::blocking::Client::builder().timeout(Duration::from_secs(8)).build().ok()?;
    let regs: &[Region] = match region {
        Some(Region::Global) => &[Region::Global],
        Some(Region::China) => &[Region::China],
        None => &[Region::Global, Region::China],
    };
    for reg in regs {
        for url in reg.endpoints() {
            let Ok(resp) = client
                .get(url)
                .header("Authorization", format!("Bearer {key}"))
                .header("Content-Type", "application/json")
                .send()
            else {
                continue;
            };
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>() {
                    return Some(val);
                }
            }
        }
    }
    None
}

fn discover_minimax_code_auth(ctx: &ScanContext, now_ms: i64) -> Option<(String, Region, bool)> {
    let mut roots: Vec<PathBuf> = ["MINIMAX_DATA_DIR", "MAVIS_DATA_DIR"]
        .into_iter()
        .filter_map(|k| std::env::var(k).ok())
        .filter(|v| !v.trim().is_empty())
        .map(|v| PathBuf::from(v.trim()))
        .collect();
    roots.extend(ctx.homes.iter().map(|h| h.join(".minimax")));
    for root in roots {
        for (reg_str, reg) in [("cn", Region::China), ("en", Region::Global)] {
            let dir = root.join("auth").join("prod").join(reg_str).join("mcode-public");
            if let Ok(raw) = fs::read_to_string(dir.join("auth-state.json")) {
                if serde_json::from_str::<Value>(&raw).is_ok_and(|v| v["status"] == "signed_out") {
                    continue;
                }
            }
            let Ok(v) = fs::read_to_string(dir.join("auth.json"))
                .and_then(|s| serde_json::from_str::<Value>(&s).map_err(std::io::Error::other))
            else {
                continue;
            };
            let Some(tok) = v["accessToken"]
                .as_str()
                .or_else(|| v["access_token"].as_str())
                .or_else(|| v["token"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let exp = v["expiresAtMs"]
                .as_i64()
                .or_else(|| v["expires_at_ms"].as_i64())
                .is_some_and(|e| e > 0 && e <= now_ms);
            return Some((tok.to_string(), reg, exp));
        }
    }
    None
}

fn short_hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))[..12].to_string()
}

pub fn scan(_ctx: &ScanContext, _tracker: &mut TrackerState) -> ScanOutput {
    ScanOutput::default()
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let mut results = Vec::new();
    for (key, reg) in discover_plan_keys(ctx) {
        let id = format!("minimax:{}", short_hash(&key));
        if let Some(body) = fetch_remains(&key, reg) {
            if let Some(view) = parse_minimax_remains(&body, AgentKind::MiniMax, &id, ctx.now_ms) {
                results.push(view);
            }
        }
    }
    if let Some((token, reg, expired)) = discover_minimax_code_auth(ctx, ctx.now_ms) {
        let id = format!("minimax_code:{}", short_hash(&token));
        if expired {
            results.push(make_view(
                id,
                AgentKind::MiniMaxCode,
                "MiniMax Code",
                None,
                QuotaStatus::AuthRequired,
                vec![],
                Some("MiniMax Code access token expired; open MiniMax Code to renew.".into()),
                ctx.now_ms,
            ));
        } else if let Some(body) = fetch_remains(&token, Some(reg)) {
            if let Some(view) = parse_minimax_remains(&body, AgentKind::MiniMaxCode, &id, ctx.now_ms) {
                results.push(view);
            }
        }
    }
    results
}
