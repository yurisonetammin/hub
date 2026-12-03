use crate::agents::common::parse_rfc3339_ms;
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext, ScanOutput, TrackerState,
};
use crate::protocol::AgentKind;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::process::Command;
use std::time::Duration;

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|n: &f64| n.is_finite() && *n >= 0.0)
}

fn short_hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))[..12].to_string()
}

fn valid_key(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty() && !t.starts_with('!') && !t.bytes().any(|b| matches!(b, 0 | b'\r' | b'\n')))
        .then(|| t.to_string())
}

fn status_for(windows: &[QuotaWindow]) -> QuotaStatus {
    if windows.iter().any(|w| w.used_pct.unwrap_or(0.0) >= 100.0) {
        QuotaStatus::RateLimited
    } else if windows.is_empty() {
        QuotaStatus::Unavailable
    } else {
        QuotaStatus::Ok
    }
}

/// Parses GLM Coding Plan `/api/monitor/usage/quota/limit` JSON into `AccountQuotaView`.
pub fn parse_glm_quota(root: &Value, account_id: &str, now_ms: i64) -> Option<AccountQuotaView> {
    if root["success"] != true || num(&root["code"]) != Some(200.0) {
        return None;
    }
    let limits = root["data"]["limits"].as_array()?;
    let plan = root["data"]["planName"]
        .as_str()
        .or_else(|| root["data"]["level"].as_str())
        .map(str::to_string);

    let mut windows = Vec::new();
    for item in limits {
        let Some(kind) = item["type"]
            .as_str()
            .filter(|s| matches!(*s, "TOKENS_LIMIT" | "CREDIT_LIMIT" | "TIME_LIMIT"))
        else {
            continue;
        };
        let unit_code = item["unit"].as_i64().unwrap_or(0);
        let count = num(&item["number"]).unwrap_or(1.0);
        let mut used_pct = num(&item["percentage"]).unwrap_or(0.0);
        let capacity = num(&item["usage"]);
        let current = num(&item["currentValue"]);
        if let Some(cap) = capacity.filter(|c| *c > 0.0) {
            if let Some(u) = num(&item["remaining"])
                .map(|r| (cap - r).max(current.unwrap_or(0.0)))
                .or(current)
            {
                used_pct = (u / cap * 100.0).clamp(0.0, 100.0);
            }
        }
        let used_pct = used_pct.clamp(0.0, 100.0);
        let period = match (kind, unit_code, count as u64) {
            ("TIME_LIMIT", 5, 1) => "Monthly MCP".to_string(),
            (_, 3, h) => format!("{h}h"),
            (_, 1, d) => format!("{d}d"),
            (_, 6, 1) => "Weekly".to_string(),
            (_, 5, m) => format!("{m}m"),
            _ => "Quota".to_string(),
        };
        let unit = match kind {
            "CREDIT_LIMIT" => "credits",
            "TIME_LIMIT" => "calls",
            _ => "tokens",
        };
        windows.push(QuotaWindow {
            label: format!("{period} ({unit})"),
            used_pct: Some(used_pct),
            remaining_pct: Some((100.0 - used_pct).max(0.0)),
            used: current,
            limit: capacity,
            unit: Some(unit.to_string()),
            resets_at_ms: num(&item["nextResetTime"]).map(|n| n as i64).filter(|t| *t > 0),
        });
    }

    Some(AccountQuotaView {
        id: account_id.to_string(),
        agent: AgentKind::Glm,
        provider: "GLM Coding Plan".to_string(),
        account_label: plan.clone(),
        plan,
        status: status_for(&windows),
        windows,
        balance: None,
        balance_currency: None,
        note: None,
        updated_at_ms: now_ms, reset_credits: None,
    })
}

struct GlmCred {
    host: String,
    key: String,
    org: Option<String>,
    project: Option<String>,
}

fn discover_glm_creds(ctx: &ScanContext) -> Vec<GlmCred> {
    let mut creds = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |host: &str, raw: &str, org: Option<String>, project: Option<String>| {
        if let Some(key) = valid_key(raw) {
            if seen.insert(format!("{host}:{key}")) {
                creds.push(GlmCred { host: host.to_string(), key, org, project });
            }
        }
    };
    for (var, host) in [
        ("ZAI_API_KEY", "api.z.ai"),
        ("ZAI_CODING_CN_API_KEY", "open.bigmodel.cn"),
        ("BIGMODEL_API_KEY", "open.bigmodel.cn"),
        ("ZHIPU_API_KEY", "open.bigmodel.cn"),
        ("ZHIPUAI_API_KEY", "open.bigmodel.cn"),
        ("GLM_API_KEY", "open.bigmodel.cn"),
    ] {
        if let Ok(v) = std::env::var(var) {
            push(host, &v, None, None);
        }
    }
    if let Ok(v) = std::env::var("Z_AI_API_KEY") {
        let host = if std::env::var("Z_AI_REGION").ok().as_deref() == Some("bigmodel-cn") {
            "open.bigmodel.cn"
        } else {
            "api.z.ai"
        };
        let team = std::env::var("Z_AI_USAGE_SCOPE").ok().as_deref() == Some("team");
        let org = team.then(|| std::env::var("Z_AI_ORGANIZATION").ok()).flatten();
        let proj = team.then(|| std::env::var("Z_AI_PROJECT").ok()).flatten();
        push(host, &v, org, proj);
    }
    for home in &ctx.homes {
        for name in ["settings.local.json", "settings.json"] {
            if let Ok(v) = fs::read_to_string(home.join(".claude").join(name))
                .and_then(|s| serde_json::from_str::<Value>(&s).map_err(std::io::Error::other))
            {
                let host = v["env"]["ANTHROPIC_BASE_URL"].as_str().and_then(|b| {
                    if b.contains("bigmodel.cn") {
                        Some("open.bigmodel.cn")
                    } else if b.contains("z.ai") {
                        Some("api.z.ai")
                    } else {
                        None
                    }
                });
                if let (Some(h), Some(k)) = (
                    host,
                    v["env"]["ANTHROPIC_AUTH_TOKEN"]
                        .as_str()
                        .or_else(|| v["env"]["ANTHROPIC_API_KEY"].as_str()),
                ) {
                    push(h, k, None, None);
                }
            }
        }
        let oc = home.join(".local").join("share").join("opencode").join("auth.json");
        if let Ok(v) = fs::read_to_string(&oc)
            .and_then(|s| serde_json::from_str::<Value>(&s).map_err(std::io::Error::other))
        {
            for (id, host) in [
                ("zai-coding-plan", "api.z.ai"),
                ("zhipuai-coding-plan", "open.bigmodel.cn"),
            ] {
                if v[id]["type"] == "api" {
                    if let Some(k) = v[id]["key"].as_str() {
                        push(host, k, None, None);
                    }
                }
            }
        }
    }
    creds
}

fn fetch_glm(cred: &GlmCred) -> Option<Value> {
    let client = reqwest::blocking::Client::builder().timeout(Duration::from_secs(8)).build().ok()?;
    let url = format!(
        "https://{}/api/monitor/usage/quota/limit{}",
        cred.host,
        if cred.org.is_some() { "?type=2" } else { "" }
    );
    let mut req = client.get(&url).header("Authorization", format!("Bearer {}", cred.key));
    if let Some(org) = &cred.org {
        req = req.header("Bigmodel-Organization", org);
    }
    if let Some(proj) = &cred.project {
        req = req.header("Bigmodel-Project", proj);
    }
    let resp = req.send().ok()?;
    resp.status().is_success().then(|| resp.json::<Value>().ok()).flatten()
}

/// Parses `arkcli usage plan --format json` output into `AccountQuotaView`.
pub fn parse_ark_usage(body: &Value, now_ms: i64) -> Option<AccountQuotaView> {
    let items = body["items"].as_array()?;
    let viewer = &body["viewer"];
    if viewer["auth_method"].as_str().is_some_and(|m| m.eq_ignore_ascii_case("none")) {
        return Some(AccountQuotaView {
            id: "ark:default".to_string(),
            agent: AgentKind::Ark,
            provider: "Volcengine Ark".to_string(),
            account_label: None,
            plan: None,
            status: QuotaStatus::AuthRequired,
            windows: Vec::new(),
            balance: None,
            balance_currency: None,
            note: Some("Run `arkcli auth login` to read Volcengine Ark quota.".to_string()),
            updated_at_ms: now_ms, reset_credits: None,
        });
    }
    let label = viewer["user_name"].as_str().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Volcengine Ark").to_string();
    let acct_id = viewer["account_id"].as_str().filter(|s| !s.is_empty()).map(|a| format!("ark:{a}")).unwrap_or_else(|| "ark:default".into());
    let mut windows = Vec::new();
    let mut plans = Vec::new();
    for item in items {
        if item["subscribed"] == false {
            continue;
        }
        let prod = match item["product"].as_str().unwrap_or("") {
            "coding-plan" => "Coding Plan",
            "agent-plan" => "Agent Plan",
            "coding-plan-team" => "Coding Plan Team",
            "agent-plan-team" => "Agent Plan Team",
            _ => continue,
        };
        let Some(periods) = item["periods"].as_array().filter(|p| !p.is_empty()) else {
            continue;
        };
        let mut added = false;
        for p in periods {
            let Some(pct) = num(&p["percent"]) else { continue };
            let plabel = match p["label"].as_str().unwrap_or("").to_ascii_lowercase().as_str() {
                "5h" | "session" | "5-hour" | "five_hour" => "5h",
                "weekly" | "week" => "Weekly",
                "monthly" | "month" => "Monthly",
                "daily" | "day" => "Daily",
                _ => continue,
            };
            let clamped = pct.clamp(0.0, 100.0);
            let resets_at_ms = p["reset_at"].as_str().and_then(parse_rfc3339_ms).or_else(|| {
                let raw = num(&p["reset_at"]).filter(|n| *n > 0.0)?;
                Some(if raw >= 1e11 { raw as i64 } else { (raw * 1000.0) as i64 })
            });
            added = true;
            windows.push(QuotaWindow {
                label: format!("{prod} · {plabel}"),
                used_pct: Some(clamped),
                remaining_pct: Some((100.0 - clamped).max(0.0)),
                used: num(&p["used"]),
                limit: num(&p["total"]),
                unit: Some("%".to_string()),
                resets_at_ms,
            });
        }
        if added {
            plans.push(prod.to_string());
        }
    }
    Some(AccountQuotaView {
        id: acct_id,
        agent: AgentKind::Ark,
        provider: "Volcengine Ark".to_string(),
        account_label: Some(label),
        plan: (!plans.is_empty()).then(|| plans.join(" + ")),
        status: status_for(&windows),
        windows,
        balance: None,
        balance_currency: None,
        note: None,
        updated_at_ms: now_ms, reset_credits: None,
    })
}

fn poll_ark_cli(now_ms: i64) -> Option<AccountQuotaView> {
    let out = Command::new("arkcli")
        .args(["usage", "plan", "--format", "json"])
        .env("ARKCLI_NO_UPDATE_NOTIFIER", "1")
        .output()
        .ok()?;
    out.status.success().then(|| serde_json::from_slice::<Value>(&out.stdout).ok()).flatten().and_then(|v| parse_ark_usage(&v, now_ms))
}

pub fn scan(_ctx: &ScanContext, _tracker: &mut TrackerState) -> ScanOutput {
    ScanOutput::default()
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let mut out = Vec::new();
    for cred in discover_glm_creds(ctx) {
        let id = format!("glm:{}", short_hash(&format!("{}:{}", cred.host, cred.key)));
        if let Some(body) = fetch_glm(&cred) {
            if let Some(view) = parse_glm_quota(&body, &id, ctx.now_ms) {
                out.push(view);
            }
        }
    }
    if let Some(ark) = poll_ark_cli(ctx.now_ms) {
        out.push(ark);
    }
    out
}
