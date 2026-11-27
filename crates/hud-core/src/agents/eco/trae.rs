//! TRAE and TRAE CN local workspace & `storage.json` (`iCubeAuthInfo`) quota reader.
use crate::agents::common::{file_mtime_ms, is_recently_modified, parse_rfc3339_ms};
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext, ScanOutput, SessionDelta,
    TrackerState,
};
use crate::protocol::{AgentKind, SessionStatus};
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAX_STORAGE_BYTES: u64 = 8 * 1024 * 1024;

struct TraeSpec {
    agent: AgentKind,
    id_prefix: &'static str,
    label: &'static str,
    dirs: &'static [&'static str],
    hosts: &'static [&'static str],
    list_path: &'static str,
}

const GLOBAL: TraeSpec = TraeSpec {
    agent: AgentKind::Trae,
    id_prefix: "trae",
    label: "TRAE",
    dirs: &["Trae", "TRAE", "TRAE SOLO"],
    hosts: &["ug-normal.trae.ai", "ug-normal.us.trae.ai"],
    list_path: "/trae/api/v1/pay/user_current_entitlement_list",
};

const CHINA: TraeSpec = TraeSpec {
    agent: AgentKind::TraeCn,
    id_prefix: "trae_cn",
    label: "TRAE CN",
    dirs: &["Trae CN", "TRAE CN", "TRAE SOLO CN"],
    hosts: &["api.trae.cn"],
    list_path: "/trae/api/v2/pay/user_current_entitlement_list",
};

pub fn scan(ctx: &ScanContext, _tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    let Some(ref appdata) = ctx.appdata else { return out };
    for spec in [&GLOBAL, &CHINA] {
        for dir_name in spec.dirs {
            let ws_root = appdata.join(dir_name).join("User").join("workspaceStorage");
            let Ok(entries) = fs::read_dir(&ws_root) else { continue };
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_dir() || !is_recently_modified(&p, 15 * 60) { continue; }
                let folder_id = p.file_name().and_then(|s| s.to_str()).unwrap_or("ws");
                let cwd = read_workspace_folder(&p.join("workspace.json"));
                let mut delta = SessionDelta::new(
                    spec.agent,
                    format!("{}:ws:{folder_id}", spec.id_prefix),
                    SessionStatus::Running,
                    format!("{} IDE 工作区活跃", spec.label),
                    file_mtime_ms(&p),
                );
                delta.cwd = cwd;
                delta.client_surface = Some("IDE".into());
                out.sessions.push(delta);
            }
        }
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let Some(ref appdata) = ctx.appdata else { return Vec::new() };
    let mut out = Vec::new();
    for spec in [&GLOBAL, &CHINA] {
        if let Some(auth) = read_local_auth(appdata, spec) {
            if let Some(view) = fetch_entitlements(spec, &auth, ctx.now_ms) {
                out.push(view);
            }
        }
    }
    out
}

#[derive(Debug, Clone)]
pub(crate) struct TraeLocalAuth {
    pub token: String,
    pub user_id: Option<String>,
    pub email: Option<String>,
    pub nickname: Option<String>,
    pub host: Option<String>,
}

fn read_local_auth(appdata: &Path, spec: &TraeSpec) -> Option<TraeLocalAuth> {
    for dir in spec.dirs {
        let path = appdata.join(dir).join("User").join("globalStorage").join("storage.json");
        let meta = fs::metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > MAX_STORAGE_BYTES { continue; }
        let storage: Value = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
        if let Some(auth) = parse_storage_auth(&storage) {
            return Some(auth);
        }
    }
    None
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
        Value::String(s) if s.trim().starts_with('{') => serde_json::from_str::<Value>(s.trim()).ok()?,
        _ => return None,
    };
    let token = val["token"]
        .as_str()
        .or_else(|| val["aiToken"].as_str())
        .or_else(|| val["accessToken"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_owned();
    let account = &val["account"];
    Some(TraeLocalAuth {
        token,
        user_id: val["userId"].as_str().or_else(|| account["userId"].as_str()).map(str::to_owned),
        email: account["email"].as_str().or_else(|| val["email"].as_str()).map(str::to_owned),
        nickname: account["username"].as_str().or_else(|| account["nickname"].as_str()).map(str::to_owned),
        host: val["host"].as_str().map(str::to_owned),
    })
}

fn fetch_entitlements(spec: &TraeSpec, auth: &TraeLocalAuth, now_ms: i64) -> Option<AccountQuotaView> {
    let client = Client::builder().timeout(Duration::from_secs(6)).build().ok()?;
    let mut hosts: Vec<String> = Vec::new();
    if let Some(ref h) = auth.host {
        let clean = h.trim().trim_start_matches("https://").trim_end_matches('/');
        if !clean.is_empty() { hosts.push(clean.to_owned()); }
    }
    for &h in spec.hosts {
        if !hosts.iter().any(|x| x == h) { hosts.push(h.to_owned()); }
    }
    let body_req = json!({ "require_usage": true });
    for host in hosts {
        let url = format!("https://{host}{}", spec.list_path);
        let Ok(resp) = client
            .post(&url)
            .header("Authorization", format!("Cloud-IDE-JWT {}", auth.token))
            .json(&body_req)
            .send()
        else { continue };
        if matches!(resp.status().as_u16(), 401 | 403) {
            return Some(AccountQuotaView {
                id: format!("{}:{}", spec.id_prefix, auth.user_id.as_deref().unwrap_or("default")),
                agent: spec.agent, provider: spec.label.into(),
                account_label: auth.email.clone().or_else(|| auth.nickname.clone()),
                plan: None, status: QuotaStatus::AuthRequired, windows: Vec::new(),
                balance: None, balance_currency: None,
                note: Some(format!("{} sign-in expired; re-login in {}.", spec.label, spec.label)),
                updated_at_ms: now_ms,
            });
        }
        if let Ok(raw) = resp.json::<Value>() {
            if let Some(view) = parse_entitlement_response(spec.agent, spec.id_prefix, spec.label, auth, &raw, now_ms) {
                return Some(view);
            }
        }
    }
    None
}

pub(crate) fn parse_entitlement_response(
    agent: AgentKind,
    id_prefix: &str,
    label: &str,
    auth: &TraeLocalAuth,
    raw: &Value,
    now_ms: i64,
) -> Option<AccountQuotaView> {
    let body = ["data", "Result", "result", "payload"]
        .into_iter()
        .find_map(|k| raw.get(k).filter(|v| v.is_object()))
        .unwrap_or(raw);
    let packs = body["user_entitlement_pack_list"].as_array().map(Vec::as_slice).unwrap_or_default();
    let plan = detect_plan(packs);
    let mut windows = Vec::new();
    let mut rate_limited = false;

    for pack in packs {
        let quota = &pack["entitlement_base_info"]["quota"];
        let usage = &pack["usage"];
        let limit = quota["basic_usage_limit"]
            .as_f64()
            .or_else(|| quota["premium_model_fast_amount"].as_f64())
            .filter(|n| n.is_finite() && *n > 0.0);
        let used = usage["basic_usage_amount"]
            .as_f64()
            .or_else(|| usage["premium_model_fast_amount"].as_f64())
            .filter(|n| n.is_finite() && *n >= 0.0)
            .unwrap_or(0.0);
        if let Some(lim) = limit {
            let pct = (used / lim * 100.0).clamp(0.0, 100.0);
            if pct >= 100.0 { rate_limited = true; }
            let resets = pack["entitlement_base_info"]["end_time"]
                .as_i64()
                .map(|t| if t > 10_000_000_000 { t } else { t * 1000 })
                .or_else(|| pack["entitlement_base_info"]["end_time"].as_str().and_then(parse_rfc3339_ms));
            let unit = if body["is_credits_billing"] == true { "credits" } else { "requests" };
            windows.push(QuotaWindow {
                label: if unit == "credits" { "Credits".into() } else { "Fast requests".into() },
                used_pct: Some(pct), remaining_pct: Some((100.0 - pct).clamp(0.0, 100.0)),
                used: Some(used), limit: Some(lim), unit: Some(unit.into()), resets_at_ms: resets,
            });
            break;
        }
    }
    if plan.is_none() && windows.is_empty() { return None; }
    let key = auth.user_id.as_deref().or(auth.email.as_deref()).unwrap_or("default");
    Some(AccountQuotaView {
        id: format!("{id_prefix}:{key}"), agent, provider: label.into(),
        account_label: auth.email.clone().or_else(|| auth.nickname.clone()), plan,
        status: if rate_limited { QuotaStatus::RateLimited } else { QuotaStatus::Ok },
        windows, balance: None, balance_currency: None, note: None, updated_at_ms: now_ms,
    })
}

fn detect_plan(packs: &[Value]) -> Option<String> {
    const PLANS: [(i64, &str); 8] = [
        (6, "Ultra"), (4, "Pro+"), (5, "Pro+"), (1, "Pro"),
        (9, "Pro"), (8, "Lite"), (100, "尝鲜版"), (0, "Free"),
    ];
    PLANS.iter().find_map(|&(kind, name)| {
        packs
            .iter()
            .any(|p| p["entitlement_base_info"]["product_type"] == kind)
            .then(|| name.to_owned())
    })
}

fn read_workspace_folder(path: &Path) -> Option<String> {
    let val: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let uri = val["folder"].as_str()?;
    if let Ok(u) = url::Url::parse(uri) {
        if let Ok(p) = u.to_file_path() {
            return Some(p.to_string_lossy().into_owned());
        }
    }
    Some(PathBuf::from(uri).to_string_lossy().into_owned())
}
