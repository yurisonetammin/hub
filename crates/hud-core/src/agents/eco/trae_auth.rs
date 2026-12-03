//! TRAE & TRAE CN local `storage.json` (`ByteCrypto` AES-128-CBC) + web session quota reader.
use super::trae::decrypt_byte_crypto;
use crate::agents::common::parse_rfc3339_ms;
use crate::agents::crypto::WebSession;
use crate::agents::types::{AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext};
use crate::protocol::AgentKind;
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::time::Duration;

const MAX_STORAGE_BYTES: u64 = 8 * 1024 * 1024;

pub(crate) struct TraeSpec {
    pub agent: AgentKind,
    pub id_prefix: &'static str,
    pub label: &'static str,
    pub china: bool,
    pub dirs: &'static [&'static str],
    pub origin: &'static str,
    pub web_host: &'static str,
    pub hosts: &'static [&'static str],
    pub list_path: &'static str,
}

#[derive(Debug, Clone)]
pub(crate) struct TraeLocalAuth {
    pub token: String,
    pub user_id: Option<String>,
    pub email: Option<String>,
    pub nickname: Option<String>,
    pub host: Option<String>,
    pub region: Option<String>,
}

pub(crate) const GLOBAL: TraeSpec = TraeSpec {
    agent: AgentKind::Trae,
    id_prefix: "trae",
    label: "TRAE",
    china: false,
    dirs: &["Trae", "TRAE", "TRAE SOLO"],
    origin: "https://www.trae.ai",
    web_host: "trae.ai",
    hosts: &["ug-normal.trae.ai", "ug-normal.us.trae.ai"],
    list_path: "/trae/api/v1/pay/user_current_entitlement_list",
};

pub(crate) const CHINA: TraeSpec = TraeSpec {
    agent: AgentKind::TraeCn,
    id_prefix: "trae_cn",
    label: "TRAE CN",
    china: true,
    dirs: &["Trae CN", "TRAE CN", "TRAE SOLO CN"],
    origin: "https://www.trae.cn",
    web_host: "trae.cn",
    hosts: &["api.trae.cn"],
    list_path: "/trae/api/v2/pay/user_current_entitlement_list",
};

pub(crate) fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let mut out = Vec::new();
    for spec in [&GLOBAL, &CHINA] {
        let mut local_view = None;
        if let Some(appdata) = ctx.appdata.as_deref() {
            if let Some(auth) = read_local_auth(appdata, spec) {
                if let Some(view) = fetch_local(spec, &auth, ctx.now_ms) {
                    if matches!(view.status, QuotaStatus::Ok | QuotaStatus::RateLimited) {
                        out.push(view);
                        continue;
                    }
                    local_view = Some(view);
                }
            }
        }
        if let Some(session) = ctx.web_session(spec.agent.cli_arg(), spec.web_host) {
            if let Some(view) = fetch_web(spec, session, ctx.now_ms) {
                if matches!(view.status, QuotaStatus::Ok | QuotaStatus::RateLimited) || local_view.is_none() {
                    out.push(view);
                    continue;
                }
            }
        }
        if let Some(view) = local_view {
            out.push(view);
        }
    }
    out
}

pub(crate) fn read_local_auth(appdata: &Path, spec: &TraeSpec) -> Option<TraeLocalAuth> {
    for dir in spec.dirs {
        let path = appdata.join(dir).join("User").join("globalStorage").join("storage.json");
        let Ok(meta) = fs::metadata(&path) else { continue; };
        if !meta.is_file() || meta.len() > MAX_STORAGE_BYTES { continue; }
        let Ok(bytes) = fs::read(&path) else { continue; };
        let Ok(storage) = serde_json::from_slice::<Value>(&bytes) else { continue; };
        if let Some(auth) = parse_storage_auth(&storage) {
            return Some(auth);
        }
    }
    None
}

pub fn poll_web_session(
    agent: AgentKind,
    session: &WebSession,
    now_ms: i64,
) -> Option<AccountQuotaView> {
    let spec = match agent {
        AgentKind::Trae => &GLOBAL,
        AgentKind::TraeCn => &CHINA,
        _ => return None,
    };
    fetch_web(spec, session, now_ms)
}

pub(crate) fn parse_storage_auth(storage: &Value) -> Option<TraeLocalAuth> {
    let map = storage.as_object()?;
    let entry = map.get("iCubeAuthInfo://icube.cloudide").or_else(|| {
        map.iter().find_map(|(k, v)| {
            let suffix = k.strip_prefix("iCubeAuthInfo://")?;
            (!suffix.starts_with("icube-dc:") && suffix != "usertag").then_some(v)
        })
    })?;
    let val = match entry {
        Value::Object(_) => entry.clone(),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed == "null" { return None; }
            if trimmed.starts_with('{') {
                serde_json::from_str::<Value>(trimmed).ok()?
            } else {
                let plain = decrypt_byte_crypto(trimmed)?;
                serde_json::from_slice::<Value>(&plain).ok()?
            }
        }
        _ => return None,
    };
    let text = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    let token = text(&val["token"]).or_else(|| text(&val["aiToken"])).or_else(|| text(&val["accessToken"]))?;
    let acc = &val["account"];
    Some(TraeLocalAuth {
        token,
        user_id: text(&val["userId"]).or_else(|| text(&acc["userId"])).or_else(|| val["userId"].as_i64().map(|n| n.to_string())),
        email: text(&acc["email"]).or_else(|| text(&val["email"])),
        nickname: text(&acc["username"]).or_else(|| text(&acc["nickname"])).or_else(|| text(&val["nickname"])),
        host: text(&val["host"]).or_else(|| text(&val["loginHost"])),
        region: text(&val["region"]).or_else(|| text(&val["userTag"])).or_else(|| text(&val["storeRegion"])),
    })
}

fn fetch_local(spec: &TraeSpec, auth: &TraeLocalAuth, now_ms: i64) -> Option<AccountQuotaView> {
    let client = Client::builder().timeout(Duration::from_secs(8)).build().ok()?;
    let mut bases = Vec::new();
    if let Some(ref h) = auth.host {
        let clean = h.trim().trim_start_matches("https://").trim_end_matches('/');
        if !clean.is_empty() { bases.push(format!("https://{clean}")); }
    }
    if spec.china {
        bases.push("https://api.trae.cn".into());
    } else {
        match auth.region.as_deref().unwrap_or_default().to_ascii_uppercase().as_str() {
            "SG" | "US" => bases.push("https://growsg-normal.trae.ai".into()),
            "USTTP" => bases.push("https://grow-normal.traeapi.us".into()),
            _ => bases.push("https://grow-normal.trae.ai".into()),
        }
    }
    for h in spec.hosts {
        let url = format!("https://{h}");
        if !bases.contains(&url) { bases.push(url); }
    }
    let header_val = format!("Cloud-IDE-JWT {}", auth.token);
    for base in bases {
        let ent_paths = if spec.china {
            ["/trae/api/v2/pay/ide_user_ent_usage", "/trae/api/v1/pay/ide_user_ent_usage", spec.list_path]
        } else {
            ["/trae/api/v1/pay/ide_user_ent_usage", spec.list_path, spec.list_path]
        };
        for p in ent_paths {
            let body = if p == spec.list_path { json!({"require_usage": true, "full_data": true}) } else { json!({"require_usage": true, "req_source": 2}) };
            let Ok(resp) = client.post(format!("{base}{p}")).header("Authorization", &header_val).header("User-Agent", "Trae/1.0.0").json(&body).send() else { continue; };
            if matches!(resp.status().as_u16(), 401 | 403) { return Some(auth_req(spec, auth, now_ms)); }
            if let Ok(raw) = resp.json::<Value>() {
                if raw["code"] == 1001 || unwrap(&raw)["code"] == 1001 { return Some(auth_req(spec, auth, now_ms)); }
                if let Some(view) = parse_entitlement_response(spec.agent, spec.id_prefix, spec.label, auth, &raw, now_ms) {
                    return Some(view);
                }
            }
        }
    }
    None
}

fn fetch_web(spec: &TraeSpec, session: &WebSession, now_ms: i64) -> Option<AccountQuotaView> {
    let client = Client::builder().timeout(Duration::from_secs(10)).build().ok()?;
    let referer = format!("{}/", spec.origin);
    for host in spec.hosts {
        let ex_resp = client.post(format!("https://{host}/cloudide/api/v3/common/GetUserToken"))
            .header("Cookie", &session.cookie).header("User-Agent", &session.user_agent)
            .header("Origin", spec.origin).header("Referer", &referer).json(&json!({})).send().ok();
        let Some(resp) = ex_resp else { continue };
        if matches!(resp.status().as_u16(), 401 | 403) {
            return Some(AccountQuotaView {
                id: format!("{}:web", spec.id_prefix), agent: spec.agent, provider: spec.label.into(),
                account_label: None, plan: None, status: QuotaStatus::AuthRequired, windows: Vec::new(),
                balance: None, balance_currency: None, note: Some(format!("{} web sign-in expired.", spec.label)),
                updated_at_ms: now_ms, reset_credits: None,
            });
        }
        let Ok(ex) = resp.json::<Value>() else { continue };
        let Some(token) = ex["Result"]["Token"].as_str().map(str::trim).filter(|s| !s.is_empty()) else { continue };
        let Ok(list_resp) = client.post(format!("https://{host}{}", spec.list_path))
            .header("Cookie", &session.cookie).header("Authorization", format!("Cloud-IDE-JWT {token}"))
            .header("User-Agent", &session.user_agent).header("Origin", spec.origin).header("Referer", &referer)
            .json(&json!({"require_usage": true, "full_data": true})).send() else { continue };
        if let Ok(raw) = list_resp.json::<Value>() {
            let auth = TraeLocalAuth { token: String::new(), user_id: None, email: None, nickname: None, host: None, region: None };
            if let Some(view) = parse_entitlement_response(spec.agent, spec.id_prefix, spec.label, &auth, &raw, now_ms) {
                return Some(view);
            }
        }
    }
    None
}

fn auth_req(spec: &TraeSpec, auth: &TraeLocalAuth, now_ms: i64) -> AccountQuotaView {
    AccountQuotaView {
        id: format!("{}:{}", spec.id_prefix, auth.user_id.as_deref().unwrap_or("default")),
        agent: spec.agent, provider: spec.label.into(),
        account_label: auth.email.clone().or_else(|| auth.nickname.clone()),
        plan: None, status: QuotaStatus::AuthRequired, windows: Vec::new(),
        balance: None, balance_currency: None,
        note: Some(format!("{} sign-in expired; re-login in {}.", spec.label, spec.label)),
        updated_at_ms: now_ms, reset_credits: None,
    }
}

fn unwrap(raw: &Value) -> &Value {
    ["data", "Result", "result", "payload"].into_iter().find_map(|k| raw.get(k).filter(|v| v.is_object())).unwrap_or(raw)
}

pub(crate) fn parse_entitlement_response(
    agent: AgentKind, id_prefix: &str, label: &str, auth: &TraeLocalAuth, raw: &Value, now_ms: i64,
) -> Option<AccountQuotaView> {
    let body = unwrap(raw);
    let packs = body["user_entitlement_pack_list"].as_array().map(Vec::as_slice).unwrap_or_default();
    let plan = detect_plan(packs);
    let mut windows = Vec::new();
    let resets = packs.first().and_then(|p| p["entitlement_base_info"]["end_time"].as_i64()
        .map(|t| if t > 10_000_000_000 { t } else { t * 1000 })
        .or_else(|| p["entitlement_base_info"]["end_time"].as_str().and_then(parse_rfc3339_ms)));

    let pair = if body["is_credits_billing"] == true {
        let mut tot = 0.0;
        let mut left = 0.0;
        for p in packs {
            if let Some(lim) = p["entitlement_base_info"]["quota"]["credits_limit"]
                .as_f64()
                .filter(|n| *n > 0.0 && n.is_finite())
            {
                let u = p["usage"]["credits_amount"].as_f64().unwrap_or(0.0).max(0.0);
                tot += lim;
                left += (lim - u).max(0.0);
            }
        }
        (tot > 0.0)
            .then_some(((tot - left).max(0.0), tot, "credits", "Credits"))
            .or_else(|| {
                let u = body["usage_summary"]["consumed_amount"].as_f64()?;
                let t = body["usage_summary"]["total_amount"].as_f64().filter(|n| *n > 0.0)?;
                Some((u, t, "credits", "Credits"))
            })
            .or_else(|| fallback_pack_pair(packs, "credits", "Credits"))
    } else {
        fallback_pack_pair(packs, "requests", "Fast requests")
    };
    let mut rate_limited = false;
    if let Some((used, lim, unit, wlabel)) = pair {
        let pct = (used / lim * 100.0).clamp(0.0, 100.0);
        if pct >= 100.0 { rate_limited = true; }
        windows.push(QuotaWindow {
            label: wlabel.into(), used_pct: Some(pct), remaining_pct: Some((100.0 - pct).clamp(0.0, 100.0)),
            used: Some(used), limit: Some(lim), unit: Some(unit.into()), resets_at_ms: resets,
        });
    }
    if plan.is_none() && windows.is_empty() { return None; }
    let key = auth.user_id.as_deref().or(auth.email.as_deref()).unwrap_or("default");
    Some(AccountQuotaView {
        id: format!("{id_prefix}:{key}"), agent, provider: label.into(),
        account_label: auth.email.clone().or_else(|| auth.nickname.clone()), plan,
        status: if rate_limited { QuotaStatus::RateLimited } else { QuotaStatus::Ok },
        windows, balance: None, balance_currency: None, note: None, updated_at_ms: now_ms, reset_credits: None,
    })
}

fn fallback_pack_pair(
    packs: &[Value],
    unit: &'static str,
    label: &'static str,
) -> Option<(f64, f64, &'static str, &'static str)> {
    packs.iter().find_map(|p| {
        let q = &p["entitlement_base_info"]["quota"];
        let u = &p["usage"];
        let lim = q["basic_usage_limit"]
            .as_f64()
            .or_else(|| q["premium_model_fast_request_limit"].as_f64())
            .or_else(|| q["premium_model_fast_amount"].as_f64())
            .filter(|n| n.is_finite() && *n > 0.0)?;
        let used = u["basic_usage_amount"]
            .as_f64()
            .or_else(|| u["premium_model_fast_request_amount"].as_f64())
            .or_else(|| u["premium_model_fast_amount"].as_f64())
            .filter(|n| n.is_finite() && *n >= 0.0)
            .unwrap_or(0.0);
        Some((used, lim, unit, label))
    })
}

fn detect_plan(packs: &[Value]) -> Option<String> {
    const PLANS: [(i64, &str); 8] = [(6, "Ultra"), (4, "Pro+"), (5, "Pro+"), (1, "Pro"), (9, "Pro"), (8, "Lite"), (100, "尝鲜版"), (0, "Free")];
    PLANS.iter().find_map(|&(kind, name)| packs.iter().any(|p| p["entitlement_base_info"]["product_type"] == kind).then(|| name.to_owned()))
}
