use crate::agents::common::{
    is_local_provider_url, make_event_key, parse_rfc3339_ms, project_from_cwd, with_readonly_sqlite,
};
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext, ScanOutput, SessionDelta,
    TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const DEFAULT_PORTAL: &str = "https://portal.nousresearch.com";
const EXPIRY_SKEW_MS: i64 = 60_000;

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for (root, profile) in hermes_roots(ctx) {
        let db = root.join("state.db");
        if db.is_file() {
            scan_state_db(&db, profile.as_deref(), tracker, &mut out);
        }
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let Some(signin) = find_nous_signin(ctx) else { return Vec::new() };
    if signin.expires_ms.is_some_and(|exp| exp <= ctx.now_ms + EXPIRY_SKEW_MS) {
        return vec![AccountQuotaView {
            id: "hermes:nous".into(), agent: AgentKind::Hermes, provider: "Nous Portal".into(),
            account_label: None, plan: None, status: QuotaStatus::Unavailable, windows: Vec::new(),
            balance: None, balance_currency: None,
            note: Some("Token expired; Hermes renews it on next run".into()),
            updated_at_ms: ctx.now_ms, reset_credits: None,
        }];
    }
    let Ok(client) = reqwest::blocking::Client::builder().timeout(Duration::from_secs(8)).build()
    else { return Vec::new() };
    let resp = client
        .get(format!("{}/api/oauth/account", signin.portal))
        .header("Authorization", format!("Bearer {}", signin.token))
        .header("Accept", "application/json")
        .send();
    match resp {
        Ok(r) if r.status().as_u16() == 401 => vec![AccountQuotaView {
            id: "hermes:nous".into(), agent: AgentKind::Hermes, provider: "Nous Portal".into(),
            account_label: None, plan: None, status: QuotaStatus::AuthRequired, windows: Vec::new(),
            balance: None, balance_currency: None,
            note: Some("Nous Portal sign-in rejected; re-authenticate in Hermes".into()),
            updated_at_ms: ctx.now_ms, reset_credits: None,
        }],
        Ok(r) if r.status().is_success() => r
            .json::<Value>()
            .ok()
            .and_then(|body| parse_nous_account(&body, ctx.now_ms))
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

fn hermes_roots(ctx: &ScanContext) -> Vec<(PathBuf, Option<String>)> {
    let mut roots = Vec::new();
    if let Ok(env_home) = std::env::var("HERMES_HOME") {
        let p = PathBuf::from(env_home);
        if p.is_dir() { roots.push((p, None)); }
    }
    for home in &ctx.homes {
        let base = home.join(".hermes");
        if base.is_dir() {
            roots.push((base.clone(), None));
            if let Ok(entries) = fs::read_dir(base.join("profiles")) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        if let Some(name) = p.file_name().and_then(|s| s.to_str()).map(str::to_owned) {
                            roots.push((p, Some(name)));
                        }
                    }
                }
            }
        }
    }
    roots
}

pub(crate) fn scan_state_db(
    db_path: &Path,
    profile: Option<&str>,
    tracker: &mut TrackerState,
    out: &mut ScanOutput,
) {
    let sessions_res = with_readonly_sqlite(db_path, |conn| {
        let cols = table_columns(conn, "sessions");
        if !cols.contains("id") || !cols.contains("started_at") {
            return Err("missing sessions columns".into());
        }
        let col = |name: &str| if cols.contains(name) { format!("s.{name}") } else { "NULL".into() };
        let sql = format!(
            "SELECT s.id, s.started_at, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {} \
             FROM sessions s ORDER BY s.rowid DESC LIMIT 50",
            col("title"), col("cwd"), col("source"), col("model"), col("billing_provider"),
            col("billing_base_url"), col("input_tokens"), col("output_tokens"),
            col("cache_read_tokens"), col("cache_write_tokens"), col("ended_at"), col("last_activity_at"),
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        let mut collected = Vec::new();
        while let Ok(Some(row)) = rows.next() {
            let id: String = row.get(0).unwrap_or_default();
            if id.trim().is_empty() { continue; }
            collected.push((
                id, row_time_ms(row, 1).unwrap_or(0),
                row.get::<_, Option<String>>(2).ok().flatten(),
                row.get::<_, Option<String>>(3).ok().flatten(),
                row.get::<_, Option<String>>(4).ok().flatten(),
                row.get::<_, Option<String>>(5).ok().flatten(),
                row.get::<_, Option<String>>(6).ok().flatten(),
                row.get::<_, Option<String>>(7).ok().flatten(),
                row.get::<_, i64>(8).unwrap_or(0).max(0) as u64,
                row.get::<_, i64>(9).unwrap_or(0).max(0) as u64,
                row.get::<_, i64>(10).unwrap_or(0).max(0) as u64,
                row.get::<_, i64>(11).unwrap_or(0).max(0) as u64,
                row_time_ms(row, 12), row_time_ms(row, 13),
            ));
        }
        Ok(collected)
    });

    let Ok(rows) = sessions_res else { return };
    for (raw_id, started, title, cwd, src_lbl, model_opt, provider, base_url, in_t, out_t, cr_t, cw_t, ended, last_act) in rows {
        let session_id = match profile {
            Some(p) => format!("hermes:{p}:{raw_id}"),
            None => format!("hermes:{raw_id}"),
        };
        let updated_ms = ended.into_iter().chain(last_act).chain(Some(started)).max().unwrap_or(started);
        let model = model_opt.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "hermes-4-405b".into());
        let is_local = base_url.as_deref().is_some_and(is_local_provider_url)
            || provider.as_deref().is_some_and(is_local_provider_url);

        let prev = tracker.cumulative_tokens.get(&session_id).copied().unwrap_or((0, 0, 0, 0, 0));
        let (d_in, d_out, d_cr, d_cw) = (
            in_t.saturating_sub(prev.0), out_t.saturating_sub(prev.1),
            cr_t.saturating_sub(prev.3), cw_t.saturating_sub(prev.4),
        );
        if d_in > 0 || d_out > 0 || d_cr > 0 || d_cw > 0 {
            tracker.cumulative_tokens.insert(
                session_id.clone(),
                (in_t.max(prev.0), out_t.max(prev.1), 0, cr_t.max(prev.3), cw_t.max(prev.4)),
            );
            let stable = format!("tot-{}", in_t + out_t + cr_t + cw_t);
            out.usages.push(UsageDelta { tools: Vec::new(),
                event_key: make_event_key(AgentKind::Hermes, &session_id, Some(&stable), &raw_id, 1),
                timestamp_ms: updated_ms, agent: AgentKind::Hermes, session_id: session_id.clone(),
                project: project_from_cwd(AgentKind::Hermes, cwd.as_deref()), model: model.clone(),
                input_tokens: d_in, output_tokens: d_out, reasoning_tokens: 0,
                cache_read_tokens: d_cr, cache_write_tokens: d_cw,
                model_provider: provider, is_local_free: is_local,
                duration_ms: None, context_window: None, compacted: false,
            });
        }

        let status = if ended.is_some() { SessionStatus::Done } else { SessionStatus::Running };
        let mut delta = SessionDelta::new(
            AgentKind::Hermes, session_id, status, format!("Hermes 会话 ({model})"), updated_ms,
        );
        delta.cwd = cwd;
        delta.title_hint = title.or_else(|| src_lbl.map(|s| format!("Hermes · {s}")));
        delta.model = Some(model);
        out.sessions.push(delta);
    }
}

fn table_columns(conn: &rusqlite::Connection, table: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    if let Ok(mut stmt) = conn.prepare(&format!("PRAGMA table_info({table})")) {
        if let Ok(mut rows) = stmt.query([]) {
            while let Ok(Some(row)) = rows.next() {
                if let Ok(name) = row.get::<_, String>(1) { set.insert(name); }
            }
        }
    }
    set
}

fn row_time_ms(row: &rusqlite::Row<'_>, idx: usize) -> Option<i64> {
    if let Ok(n) = row.get::<_, f64>(idx) {
        if n.is_finite() && n > 0.0 { return Some(if n > 1e12 { n as i64 } else { (n * 1000.0) as i64 }); }
    }
    if let Ok(s) = row.get::<_, String>(idx) {
        if let Some(ms) = parse_rfc3339_ms(&s) { return Some(ms); }
        if let Ok(n) = s.trim().parse::<f64>() {
            if n.is_finite() && n > 0.0 { return Some(if n > 1e12 { n as i64 } else { (n * 1000.0) as i64 }); }
        }
    }
    None
}

struct NousSignIn { token: String, portal: String, expires_ms: Option<i64> }

fn find_nous_signin(ctx: &ScanContext) -> Option<NousSignIn> {
    for (root, _) in hermes_roots(ctx) {
        for rel in ["auth.json", "shared/nous_auth.json"] {
            if let Ok(raw) = fs::read_to_string(root.join(rel)) {
                if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                    if let Some(found) = extract_nous_signin(&val) { return Some(found); }
                }
            }
        }
    }
    None
}

fn extract_nous_signin(auth: &Value) -> Option<NousSignIn> {
    signin_from_state(&auth["providers"]["nous"])
        .or_else(|| auth["credential_pool"]["nous"].as_array()?.iter().find_map(signin_from_state))
        .or_else(|| signin_from_state(auth))
}

fn signin_from_state(state: &Value) -> Option<NousSignIn> {
    let token = state["access_token"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.bytes().any(|b| matches!(b, 0 | b'\r' | b'\n')))?;
    let expires_ms = state["expires_at"].as_str().and_then(parse_rfc3339_ms).or_else(|| jwt_exp_ms(token));
    let portal = state["portal_base_url"]
        .as_str()
        .and_then(trusted_nous_portal)
        .unwrap_or_else(|| DEFAULT_PORTAL.into());
    Some(NousSignIn { token: token.to_owned(), portal, expires_ms })
}

fn trusted_nous_portal(raw: &str) -> Option<String> {
    let parsed = url::Url::parse(raw.trim().trim_end_matches('/')).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    (parsed.scheme() == "https" && parsed.username().is_empty() && parsed.password().is_none()
        && (host == "nousresearch.com" || host.ends_with(".nousresearch.com")))
        .then(|| parsed.as_str().trim_end_matches('/').to_owned())
}

fn jwt_exp_ms(token: &str) -> Option<i64> {
    let payload = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    serde_json::from_slice::<Value>(&bytes).ok()?["exp"].as_f64().map(|s| (s * 1000.0) as i64)
}

pub(crate) fn parse_nous_account(body: &Value, now_ms: i64) -> Option<AccountQuotaView> {
    if !body.is_object() || !body["error"].is_null() { return None; }
    let (sub, access) = (&body["subscription"], &body["paid_service_access"]);
    let monthly = sub["monthly_credits"].as_f64().filter(|n| n.is_finite() && *n >= 0.0);
    let remaining = sub["credits_remaining"]
        .as_f64()
        .or_else(|| access["subscription_credits_remaining"].as_f64())
        .filter(|n| n.is_finite());
    let purchased = body["purchased_credits_remaining"]
        .as_f64()
        .or_else(|| access["purchased_credits_remaining"].as_f64())
        .filter(|n| n.is_finite());
    let reset_ms = sub["current_period_end"].as_str().and_then(parse_rfc3339_ms);

    let mut windows = Vec::new();
    if let (Some(m), Some(rem)) = (monthly.filter(|&v| v > 0.0), remaining) {
        let spent = (m - rem.max(0.0)).max(0.0);
        let used_pct = (spent / m * 100.0).clamp(0.0, 100.0);
        windows.push(QuotaWindow {
            label: "Monthly credits".into(), used_pct: Some(used_pct),
            remaining_pct: Some((100.0 - used_pct).clamp(0.0, 100.0)),
            used: Some(spent), limit: Some(m), unit: Some("credits".into()), resets_at_ms: reset_ms,
        });
    }
    let email = body["user"]["email"].as_str().map(str::to_owned);
    if windows.is_empty() && purchased.is_none() { return None; }
    Some(AccountQuotaView {
        id: format!("hermes:{}", email.as_deref().unwrap_or("nous")),
        agent: AgentKind::Hermes, provider: "Nous Portal".into(), account_label: email,
        plan: sub["plan_name"].as_str().map(str::to_owned), status: QuotaStatus::Ok, windows,
        balance: purchased, balance_currency: purchased.map(|_| "USD".into()),
        note: None, updated_at_ms: now_ms, reset_credits: None,
    })
}
