use crate::agents::common::with_readonly_sqlite;
pub use crate::agents::cursor::turn_log::{parse_turn_log_line, scan_turn_logs_dir};
use crate::agents::types::{ScanOutput, SessionDelta, TrackerState};
use crate::protocol::{AgentKind, SessionStatus};
use rusqlite::{types::ValueRef, Connection};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::Path;

const KEPT_MS: i64 = 30 * 86_400_000;
const ACTIVE_WINDOW_MS: i64 = 10 * 60 * 1000;

fn sql_text(row: &rusqlite::Row<'_>, idx: usize) -> Option<String> {
    match row.get_ref(idx).ok()? {
        ValueRef::Text(bytes) => std::str::from_utf8(bytes).ok().map(str::to_string),
        ValueRef::Blob(bytes) => std::str::from_utf8(bytes).ok().map(str::to_string),
        _ => None,
    }
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn truthy(v: &Value) -> bool {
    v.as_bool().unwrap_or(false) || v.as_i64() == Some(1)
}

fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",
        [table],
        |_| Ok(()),
    )
    .is_ok()
}

fn fingerprint(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for p in parts {
        hasher.update(p.as_bytes());
        hasher.update([0u8]);
    }
    format!("{:x}", hasher.finalize())[..16].to_string()
}

/// Scans Cursor's `state.vscdb` (via safe read-only copy fallback) for sessions
/// in `composerHeaders` and `cursorDiskKV`.
pub fn scan_state_db(db_path: &Path, now_ms: i64, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    let Ok(deltas) = with_readonly_sqlite(db_path, |conn| {
        Ok(read_sessions_from_conn(conn, now_ms))
    }) else {
        return out;
    };

    for (raw_id, fp, delta) in deltas {
        let kv_key = format!("cursor:hdr:{raw_id}");
        if tracker.custom_kv.get(&kv_key).map(String::as_str) == Some(fp.as_str()) {
            continue;
        }
        tracker.custom_kv.insert(kv_key, fp);
        out.sessions.push(delta);
    }
    out
}

/// Extracts Cursor sessions from an open `state.vscdb` connection.
pub fn read_sessions_from_conn(conn: &Connection, now_ms: i64) -> Vec<(String, String, SessionDelta)> {
    let mut results = Vec::new();
    let mut seen_ids = HashSet::new();

    if table_exists(conn, "composerHeaders") {
        if let Ok(mut stmt) = conn.prepare("SELECT composerId, value FROM composerHeaders") {
            if let Ok(mut rows) = stmt.query([]) {
                while let Ok(Some(row)) = rows.next() {
                    let Some(id) = sql_text(row, 0).filter(|s| is_valid_id(s)) else {
                        continue;
                    };
                    let Some(raw_val) = sql_text(row, 1) else {
                        continue;
                    };
                    let Ok(val) = serde_json::from_str::<Value>(&raw_val) else {
                        continue;
                    };
                    if let Some(entry) = parse_composer_value(&id, &val, now_ms) {
                        seen_ids.insert(id);
                        results.push(entry);
                    }
                }
            }
        }
    }

    if table_exists(conn, "cursorDiskKV") {
        let sql = "SELECT key, value FROM cursorDiskKV WHERE key LIKE 'composerData:%'";
        if let Ok(mut stmt) = conn.prepare(sql) {
            if let Ok(mut rows) = stmt.query([]) {
                while let Ok(Some(row)) = rows.next() {
                    let Some(key) = sql_text(row, 0) else {
                        continue;
                    };
                    let Some(id) = key.strip_prefix("composerData:").filter(|s| is_valid_id(s)) else {
                        continue;
                    };
                    if seen_ids.contains(id) {
                        continue;
                    }
                    let Some(raw_val) = sql_text(row, 1) else {
                        continue;
                    };
                    let Ok(val) = serde_json::from_str::<Value>(&raw_val) else {
                        continue;
                    };
                    if let Some(entry) = parse_composer_value(id, &val, now_ms) {
                        seen_ids.insert(id.to_string());
                        results.push(entry);
                    }
                }
            }
        }
    }

    results
}

fn parse_composer_value(
    id: &str,
    val: &Value,
    now_ms: i64,
) -> Option<(String, String, SessionDelta)> {
    let name = val["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let checkpoint = val["conversationCheckpointLastUpdatedAt"].as_i64();
    if truthy(&val["isDraft"]) || (name.is_none() && checkpoint.is_none()) {
        return None;
    }

    let at = [
        val["createdAt"].as_i64(),
        val["lastUpdatedAt"].as_i64(),
        checkpoint,
    ]
    .into_iter()
    .flatten()
    .filter(|t| *t > 0)
    .max()?;

    if at < now_ms - KEPT_MS {
        return None;
    }

    let archived = truthy(&val["isArchived"]);
    let cwd = val["workspaceIdentifier"]["uri"]["fsPath"]
        .as_str()
        .or_else(|| val["workspacePath"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let parent = val["subagentInfo"]["parentComposerId"]
        .as_str()
        .filter(|p| is_valid_id(p) && *p != id)
        .map(|p| format!("cursor:{p}"));
    let model = val["modelConfig"]["modelName"]
        .as_str()
        .or_else(|| val["model"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let raw_status = val["status"].as_str().unwrap_or("");
    let status = if archived {
        SessionStatus::Idle
    } else if raw_status.eq_ignore_ascii_case("running")
        || raw_status.eq_ignore_ascii_case("generating")
        || (now_ms - at) <= ACTIVE_WINDOW_MS
    {
        SessionStatus::Running
    } else {
        SessionStatus::Done
    };

    let activity = if archived {
        "Cursor 会话已归档".to_string()
    } else if status == SessionStatus::Running {
        "Cursor Agent 会话活跃".to_string()
    } else {
        "Cursor Agent 会话已完成".to_string()
    };

    let fp = fingerprint(&[
        name.unwrap_or(""),
        &at.to_string(),
        if archived { "1" } else { "0" },
        cwd.as_deref().unwrap_or(""),
        parent.as_deref().unwrap_or(""),
        model.as_deref().unwrap_or(""),
        raw_status,
    ]);

    let mut delta = SessionDelta::new(
        AgentKind::Cursor,
        format!("cursor:{id}"),
        status,
        activity,
        at,
    );
    delta.title_hint = name.map(str::to_string);
    delta.cwd = cwd;
    delta.parent_session_id = parent;
    delta.model = model;
    delta.client_surface = Some("IDE".to_string());
    Some((id.to_string(), fp, delta))
}
