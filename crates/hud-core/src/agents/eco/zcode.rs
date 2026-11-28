//! ZCode SQLite (`~/.zcode/cli/db/db.sqlite`) scanner & billing balance reader.
use crate::agents::common::{
    file_mtime_ms, make_event_key, parse_rfc3339_ms, project_from_cwd, with_readonly_sqlite,
};
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext, ScanOutput, SessionDelta,
    TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use reqwest::blocking::Client;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const BALANCE_URL: &str = "https://zcode.z.ai/api/v1/zcode-plan/billing/balance";
const MAX_CREDS_BYTES: u64 = 512 * 1024;

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for db_path in zcode_db_paths(ctx) {
        if db_path.is_file() {
            scan_zcode_db(&db_path, tracker, &mut out);
        }
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    for home in &ctx.homes {
        let creds_path = home.join(".zcode/v2/credentials.json");
        if let Some(view) = read_zcode_account(&creds_path, ctx.now_ms) {
            return vec![view];
        }
    }
    Vec::new()
}

fn zcode_db_paths(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = ctx
        .homes
        .iter()
        .map(|h| h.join(".zcode/cli/db/db.sqlite"))
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

pub(crate) fn scan_zcode_db(db_path: &Path, tracker: &mut TrackerState, out: &mut ScanOutput) {
    let kv_key = format!("zcode:rowid:{}", db_path.display());
    let after: i64 = tracker.custom_kv.get(&kv_key).and_then(|s| s.parse().ok()).unwrap_or(0);

    let queried = with_readonly_sqlite(db_path, |conn| {
        let mut sessions_map: HashMap<String, (Option<String>, Option<String>, Option<String>)> =
            HashMap::new();
        if let Ok(mut stmt) = conn.prepare("SELECT id, title, cwd, parent_session_id FROM sessions")
        {
            if let Ok(mut rows) = stmt.query([]) {
                while let Ok(Some(r)) = rows.next() {
                    if let Ok(id) = r.get::<_, String>(0) {
                        sessions_map.insert(
                            id,
                            (
                                r.get::<_, Option<String>>(1).ok().flatten(),
                                r.get::<_, Option<String>>(2).ok().flatten(),
                                r.get::<_, Option<String>>(3).ok().flatten(),
                            ),
                        );
                    }
                }
            }
        }

        let mut stmt = conn
            .prepare(
                "SELECT rowid, id, session_id, model_id, started_at, completed_at, \
                 input_tokens, output_tokens, reasoning_tokens, \
                 cache_read_input_tokens, cache_creation_input_tokens, computed_total_tokens \
                 FROM model_usage WHERE rowid > ?1 ORDER BY rowid ASC LIMIT 1000",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([after]).map_err(|e| e.to_string())?;
        let mut usage_rows = Vec::new();
        while let Ok(Some(r)) = rows.next() {
            usage_rows.push((
                r.get::<_, i64>(0).unwrap_or(0),
                r.get::<_, Option<String>>(1).ok().flatten(),
                r.get::<_, String>(2).unwrap_or_default(),
                r.get::<_, String>(3).unwrap_or_else(|_| "glm-4.5".into()),
                r.get::<_, Option<String>>(4).ok().flatten(),
                r.get::<_, Option<String>>(5).ok().flatten(),
                r.get::<_, i64>(6).unwrap_or(0).max(0) as u64,
                r.get::<_, i64>(7).unwrap_or(0).max(0) as u64,
                r.get::<_, i64>(8).unwrap_or(0).max(0) as u64,
                r.get::<_, i64>(9).unwrap_or(0).max(0) as u64,
                r.get::<_, i64>(10).unwrap_or(0).max(0) as u64,
                r.get::<_, Option<i64>>(11).ok().flatten().map(|v| v.max(0) as u64),
            ));
        }
        Ok((sessions_map, usage_rows))
    });

    let Ok((sessions_map, usage_rows)) = queried else { return };
    let fallback_ts = file_mtime_ms(db_path);
    let mut max_rowid = after;
    let mut latest_sessions: HashMap<String, SessionDelta> = HashMap::new();

    for (rowid, call_id, sid, model, started, completed, inp, out_t, reason, read, write, total) in
        usage_rows
    {
        max_rowid = max_rowid.max(rowid);
        if sid.trim().is_empty() { continue; }
        let at_ms = completed
            .as_deref()
            .and_then(parse_sql_time_ms)
            .or_else(|| started.as_deref().and_then(parse_sql_time_ms))
            .unwrap_or(fallback_ts);
        let duration_ms = started
            .as_deref()
            .and_then(parse_sql_time_ms)
            .zip(completed.as_deref().and_then(parse_sql_time_ms))
            .and_then(|(s, e)| u64::try_from(e - s).ok())
            .filter(|&d| d > 0 && d <= 3_600_000);

        let inclusive = total.is_some_and(|t| t == inp.saturating_add(out_t));
        let net_in = if inclusive && read <= inp { inp - read } else { inp };
        let net_out = if inclusive && reason <= out_t { out_t - reason } else { out_t };

        let (title, cwd, parent) = sessions_map
            .get(&sid)
            .cloned()
            .unwrap_or((None, None, None));

        if net_in + net_out + reason + read + write > 0 {
            let event_key = make_event_key(
                AgentKind::ZCode, &sid, call_id.as_deref(), "zcode", rowid.max(0) as u64,
            );
            out.usages.push(UsageDelta { tools: Vec::new(),
                event_key, timestamp_ms: at_ms, agent: AgentKind::ZCode,
                session_id: sid.clone(),
                project: project_from_cwd(AgentKind::ZCode, cwd.as_deref()),
                model: model.clone(), input_tokens: net_in, output_tokens: net_out,
                reasoning_tokens: reason, cache_read_tokens: read, cache_write_tokens: write,
                model_provider: Some("zhipu".into()), is_local_free: false,
                duration_ms, context_window: None, compacted: false,
            });
        }

        let mut delta = SessionDelta::new(
            AgentKind::ZCode, sid.clone(), SessionStatus::Running,
            format!("ZCode 会话活动 ({model})"), at_ms,
        );
        delta.title_hint = title;
        delta.cwd = cwd;
        delta.parent_session_id = parent;
        delta.model = Some(model);
        delta.last_duration_ms = duration_ms;
        latest_sessions.insert(sid, delta);
    }

    if max_rowid > after {
        tracker.custom_kv.insert(kv_key, max_rowid.to_string());
    }
    out.sessions.extend(latest_sessions.into_values());
}

fn parse_sql_time_ms(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if let Ok(n) = trimmed.parse::<i64>() {
        return Some(if n > 10_000_000_000 { n } else { n * 1000 });
    }
    parse_rfc3339_ms(trimmed)
}

fn read_zcode_account(creds_path: &Path, now_ms: i64) -> Option<AccountQuotaView> {
    let meta = fs::metadata(creds_path).ok()?;
    if !meta.is_file() || meta.len() > MAX_CREDS_BYTES { return None; }
    let creds: Value = serde_json::from_slice(&fs::read(creds_path).ok()?).ok()?;
    let raw_token = creds["zcodejwttoken"].as_str()?.trim();
    // Skip encrypted `enc:v1:` blobs unless plaintext JWT is present.
    if raw_token.is_empty() || raw_token.starts_with("enc:v1:") {
        return None;
    }
    let email = creds["email"].as_str().map(str::to_owned);
    let client = Client::builder().timeout(Duration::from_secs(6)).build().ok()?;
    let resp = client.get(BALANCE_URL).bearer_auth(raw_token).send().ok()?;
    if matches!(resp.status().as_u16(), 401 | 403) {
        return Some(AccountQuotaView {
            id: format!("zcode:{}", email.as_deref().unwrap_or("default")),
            agent: AgentKind::ZCode, provider: "ZCode".into(), account_label: email,
            plan: None, status: QuotaStatus::AuthRequired, windows: Vec::new(),
            balance: None, balance_currency: None,
            note: Some("ZCode sign-in expired; sign in again in ZCode.".into()),
            updated_at_ms: now_ms,
        });
    }
    let body: Value = resp.json().ok()?;
    parse_zcode_balance(&body, email, now_ms)
}

pub(crate) fn parse_zcode_balance(
    root: &Value,
    email: Option<String>,
    now_ms: i64,
) -> Option<AccountQuotaView> {
    if root["success"] == false { return None; }
    let data = root.get("data").filter(|d| d.is_object()).unwrap_or(root);
    let plans = data["plans"].as_array().map(Vec::as_slice).unwrap_or_default();
    let active = plans.iter().find(|p| p["status"] == "active").or_else(|| plans.first());
    let plan = active
        .and_then(|p| p["name"].as_str().or_else(|| p["plan_name"].as_str()))
        .map(str::to_owned);
    let balance = data["balance"].as_f64().or_else(|| data["remaining_credits"].as_f64());
    let mut windows = Vec::new();
    if let (Some(used), Some(total)) = (
        active.and_then(|p| p["used"].as_f64()),
        active.and_then(|p| p["total"].as_f64()).filter(|&t| t > 0.0),
    ) {
        let pct = (used / total * 100.0).clamp(0.0, 100.0);
        windows.push(QuotaWindow {
            label: "Plan quota".into(), used_pct: Some(pct),
            remaining_pct: Some((100.0 - pct).clamp(0.0, 100.0)),
            used: Some(used), limit: Some(total), unit: Some("credits".into()), resets_at_ms: None,
        });
    }
    if plan.is_none() && balance.is_none() && windows.is_empty() { return None; }
    Some(AccountQuotaView {
        id: format!("zcode:{}", email.as_deref().unwrap_or("default")),
        agent: AgentKind::ZCode, provider: "ZCode".into(), account_label: email, plan,
        status: QuotaStatus::Ok, windows, balance,
        balance_currency: balance.map(|_| "CNY".into()), note: None, updated_at_ms: now_ms,
    })
}
