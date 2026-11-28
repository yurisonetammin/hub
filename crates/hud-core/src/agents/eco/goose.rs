use crate::agents::common::{
    is_local_provider_url, make_event_key, parse_rfc3339_ms, project_from_cwd, with_readonly_sqlite,
};
use crate::agents::types::{
    AccountQuotaView, ScanContext, ScanOutput, SessionDelta, TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use rusqlite::{types::ValueRef, Connection};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const ACTIVE_WINDOW_MS: i64 = 10 * 60 * 1000;

fn sql_tables(conn: &Connection) -> HashSet<String> {
    let Ok(mut stmt) = conn.prepare("SELECT name FROM sqlite_master WHERE type='table'") else { return HashSet::new() };
    stmt.query_map([], |r| r.get::<_, String>(0)).ok().into_iter().flatten().flatten().collect()
}

fn sql_columns(conn: &Connection, table: &str) -> HashSet<String> {
    let Ok(mut stmt) = conn.prepare(&format!("PRAGMA table_info({table})")) else { return HashSet::new() };
    stmt.query_map([], |r| r.get::<_, String>(1)).ok().into_iter().flatten().flatten().collect()
}

fn sql_text(row: &rusqlite::Row<'_>, idx: usize) -> Option<String> {
    match row.get_ref(idx).ok()? {
        ValueRef::Text(b) => std::str::from_utf8(b)
            .ok()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        _ => None,
    }
}

fn sql_u64(row: &rusqlite::Row<'_>, idx: usize) -> u64 {
    match row.get_ref(idx).ok() {
        Some(ValueRef::Integer(n)) if n > 0 => n as u64,
        Some(ValueRef::Real(n)) if n.is_finite() && n > 0.0 => n as u64,
        _ => 0,
    }
}

fn sql_time_ms(row: &rusqlite::Row<'_>, idx: usize) -> Option<i64> {
    match row.get_ref(idx).ok()? {
        ValueRef::Integer(n) if n > 0 => Some(if n >= 100_000_000_000 { n } else { n * 1000 }),
        ValueRef::Real(n) if n.is_finite() && n > 0.0 => {
            Some(if n >= 1e11 { n as i64 } else { (n * 1000.0) as i64 })
        }
        ValueRef::Text(b) => {
            let s = std::str::from_utf8(b).ok()?.trim();
            parse_rfc3339_ms(s).or_else(|| {
                chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S")
                    .ok()
                    .map(|dt| dt.and_utc().timestamp_millis())
            })
        }
        _ => None,
    }
}

fn normalize_provider(raw: Option<&str>) -> Option<String> {
    let p = raw.map(str::trim).filter(|s| !s.is_empty())?.to_ascii_lowercase();
    Some(match p.as_str() {
        "gcp_vertex_ai" => "vertex".to_string(),
        "aws_bedrock" => "bedrock".to_string(),
        other => other.to_string(),
    })
}

fn model_from_config(raw: Option<&str>) -> Option<String> {
    serde_json::from_str::<Value>(raw?).ok()?["model_name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn make_usage(
    sid: String,
    key_id: &str,
    at_ms: i64,
    cwd: Option<&str>,
    model: String,
    provider: Option<String>,
    input: u64,
    output: u64,
    read: u64,
    write: u64,
) -> UsageDelta {
    let is_local_free = provider.as_deref().is_some_and(is_local_provider_url);
    UsageDelta { tools: Vec::new(),
        event_key: make_event_key(AgentKind::Goose, &sid, Some(key_id), "sessions", 0),
        timestamp_ms: at_ms,
        agent: AgentKind::Goose,
        session_id: sid,
        project: project_from_cwd(AgentKind::Goose, cwd),
        model,
        input_tokens: input,
        output_tokens: output,
        reasoning_tokens: 0,
        cache_read_tokens: read,
        cache_write_tokens: write,
        model_provider: provider,
        is_local_free,
        duration_ms: None,
        context_window: None,
        compacted: false,
    }
}

/// Discovers Goose `sessions.db` (`GOOSE_PATH_ROOT`, `%APPDATA%/Block/goose`, `~/.local/share/goose`).
pub fn discover_goose_dbs(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        if p.is_file() && seen.insert(p.clone()) {
            out.push(p);
        }
    };
    if let Some(root) = std::env::var_os("GOOSE_PATH_ROOT") {
        push(PathBuf::from(root).join("data").join("sessions").join("sessions.db"));
    }
    if let Some(appdata) = &ctx.appdata {
        push(appdata.join("Block").join("goose").join("data").join("sessions").join("sessions.db"));
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        push(PathBuf::from(xdg).join("goose").join("sessions").join("sessions.db"));
    }
    for home in &ctx.homes {
        push(home.join(".local").join("share").join("goose").join("sessions").join("sessions.db"));
    }
    out
}

/// Reads Goose `sessions.db` (`usage_ledger` schema >= 15 + `sessions` metadata/legacy totals).
pub fn read_goose_conn(conn: &Connection, now_ms: i64) -> rusqlite::Result<ScanOutput> {
    let tables = sql_tables(conn);
    if !tables.contains("sessions") {
        return Ok(ScanOutput::default());
    }
    let s_cols = sql_columns(conn, "sessions");
    if !s_cols.contains("id") {
        return Ok(ScanOutput::default());
    }
    let col = |cols: &HashSet<String>, alias: &str, name: &str| {
        if cols.contains(name) { format!("{alias}.{name}") } else { "NULL".into() }
    };
    let mut out = ScanOutput::default();
    let mut sessions_map: HashMap<String, SessionDelta> = HashMap::new();
    let mut sess_info: HashMap<String, (Option<String>, Option<String>, Option<String>)> = HashMap::new();
    let has_ledger = tables.contains("usage_ledger");

    let sess_sql = format!(
        "SELECT s.id,{},{},{},{},{},{},{},{},{},{},{},{} FROM sessions s",
        col(&s_cols, "s", "name"),
        col(&s_cols, "s", "description"),
        col(&s_cols, "s", "working_dir"),
        col(&s_cols, "s", "parent_session_id"),
        col(&s_cols, "s", "archived_at"),
        col(&s_cols, "s", "provider_name"),
        col(&s_cols, "s", "model_config_json"),
        col(&s_cols, "s", "updated_at"),
        col(&s_cols, "s", "accumulated_input_tokens"),
        col(&s_cols, "s", "accumulated_output_tokens"),
        col(&s_cols, "s", "accumulated_cache_read_tokens"),
        col(&s_cols, "s", "accumulated_cache_write_tokens"),
    );
    if let Ok(mut stmt) = conn.prepare(&sess_sql) {
        if let Ok(mut rows) = stmt.query([]) {
            while let Ok(Some(row)) = rows.next() {
                let Some(raw_id) = sql_text(row, 0) else { continue };
                let sid = format!("goose:{raw_id}");
                let title = sql_text(row, 1).or_else(|| sql_text(row, 2));
                let cwd = sql_text(row, 3);
                let parent = sql_text(row, 4).map(|p| format!("goose:{p}"));
                let archived = sql_text(row, 5).is_some();
                let provider = normalize_provider(sql_text(row, 6).as_deref());
                let model = model_from_config(sql_text(row, 7).as_deref());
                let updated_ms = sql_time_ms(row, 8).unwrap_or(0);
                sess_info.insert(raw_id, (cwd.clone(), model.clone(), provider.clone()));

                let status = if archived {
                    SessionStatus::Idle
                } else if updated_ms > 0 && (now_ms - updated_ms).abs() <= ACTIVE_WINDOW_MS {
                    SessionStatus::Running
                } else {
                    SessionStatus::Done
                };
                let mut delta = SessionDelta::new(
                    AgentKind::Goose,
                    sid.clone(),
                    status,
                    if archived { "Goose 会话已归档" } else { "Goose 会话" },
                    if updated_ms > 0 { updated_ms } else { now_ms },
                );
                delta.title_hint = title;
                delta.cwd = cwd.clone();
                delta.parent_session_id = parent;
                delta.model = model.clone();
                delta.client_surface = Some("CLI".to_string());
                sessions_map.insert(sid.clone(), delta);

                if !has_ledger {
                    let read = sql_u64(row, 11);
                    let write = sql_u64(row, 12);
                    let input = sql_u64(row, 9).saturating_sub(read).saturating_sub(write);
                    let output = sql_u64(row, 10);
                    if input + output + read + write > 0 {
                        out.usages.push(make_usage(
                            sid,
                            "total",
                            if updated_ms > 0 { updated_ms } else { now_ms },
                            cwd.as_deref(),
                            model.unwrap_or_else(|| "Unknown".into()),
                            provider,
                            input,
                            output,
                            read,
                            write,
                        ));
                    }
                }
            }
        }
    }

    if has_ledger {
        let u_cols = sql_columns(conn, "usage_ledger");
        if ["id", "session_id", "created_timestamp", "input_tokens", "output_tokens"]
            .iter()
            .all(|k| u_cols.contains(*k))
        {
            let sql = format!(
                "SELECT u.id,u.session_id,u.created_timestamp,u.input_tokens,u.output_tokens,{},{},{},{} FROM usage_ledger u ORDER BY u.id ASC",
                col(&u_cols, "u", "model"),
                col(&u_cols, "u", "cache_read_tokens"),
                col(&u_cols, "u", "cache_write_tokens"),
                col(&u_cols, "u", "cost_source"),
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(mut rows) = stmt.query([]) {
                    while let Ok(Some(row)) = rows.next() {
                        if sql_text(row, 8).as_deref() == Some("carried_forward") {
                            continue;
                        }
                        let row_id = row.get::<_, i64>(0).unwrap_or(0);
                        let (Some(raw_sid), Some(at_ms)) = (sql_text(row, 1), sql_time_ms(row, 2)) else {
                            continue;
                        };
                        let read = sql_u64(row, 6);
                        let write = sql_u64(row, 7);
                        let input = sql_u64(row, 3).saturating_sub(read).saturating_sub(write);
                        let output = sql_u64(row, 4);
                        if input + output + read + write == 0 {
                            continue;
                        }
                        let sid = format!("goose:{raw_sid}");
                        let (cwd, fallback_model, provider) =
                            sess_info.get(&raw_sid).cloned().unwrap_or((None, None, None));
                        let model = sql_text(row, 5).or(fallback_model).unwrap_or_else(|| "Unknown".into());
                        if let Some(s) = sessions_map.get_mut(&sid) {
                            if s.model.is_none() && model != "Unknown" {
                                s.model = Some(model.clone());
                            }
                            s.updated_at_ms = s.updated_at_ms.max(at_ms);
                        }
                        out.usages.push(make_usage(
                            sid,
                            &row_id.to_string(),
                            at_ms,
                            cwd.as_deref(),
                            model,
                            provider,
                            input,
                            output,
                            read,
                            write,
                        ));
                    }
                }
            }
        }
    }
    out.sessions.extend(sessions_map.into_values());
    Ok(out)
}

pub fn scan_db(db_path: &Path, now_ms: i64, tracker: &mut TrackerState) -> ScanOutput {
    let Ok(parsed) = with_readonly_sqlite(db_path, |conn| {
        read_goose_conn(conn, now_ms).map_err(|e| e.to_string())
    }) else {
        return ScanOutput::default();
    };
    let mut out = ScanOutput::default();
    for u in parsed.usages {
        if tracker.seen_ids.insert(u.event_key.clone()) {
            out.usages.push(u);
        }
    }
    for s in parsed.sessions {
        let fp = format!("{}:{:?}:{}", s.updated_at_ms, s.status, s.title_hint.as_deref().unwrap_or(""));
        let key = format!("goose:sess:{}", s.session_id);
        if tracker.custom_kv.get(&key).map(String::as_str) != Some(fp.as_str()) {
            tracker.custom_kv.insert(key, fp);
            out.sessions.push(s);
        }
    }
    out
}

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for db in discover_goose_dbs(ctx) {
        out.extend(scan_db(&db, ctx.now_ms, tracker));
    }
    out
}

pub fn poll_accounts(_ctx: &ScanContext) -> Vec<AccountQuotaView> {
    Vec::new()
}
