use crate::agents::common::{
    is_local_provider_url, make_event_key, project_from_cwd, with_readonly_sqlite,
};
use crate::agents::opencode::query::{
    build_messages_sql, load_active_tools, sql_tables, sql_text,
};
use crate::agents::opencode::StoreSpec;
use crate::agents::types::{ScanOutput, SessionDelta, TrackerState, UsageDelta};
use crate::protocol::SessionStatus;
use rusqlite::{types::ValueRef, Connection};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

const ACTIVE_WINDOW_MS: i64 = 10 * 60 * 1000;

/// Duration of a model reply in ms; returns `None` if it ended in `tool-calls`
/// because that span includes tool execution time.
pub fn reply_time(finish: &Value, time: &Value) -> Option<u64> {
    let f = finish.as_str()?;
    if f == "tool-calls" {
        return None;
    }
    let completed = time["completed"].as_f64()?;
    let created = time["created"].as_f64()?;
    let took = completed - created;
    (took.is_finite() && took >= 1.0).then_some(took as u64)
}

fn unsigned(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| {
            v.as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .map(|n| n as u64)
        })
        .unwrap_or(0)
}

fn filter_synthetic_title(title: Option<String>) -> Option<String> {
    title.filter(|s| {
        let t = s.trim();
        !t.is_empty()
            && !((t.starts_with("New session - ") || t.starts_with("Child session - "))
                && t.ends_with('Z'))
    })
}

/// Scans an OpenCode-family SQLite database (`opencode.db`, `kilo.db`, `mimocode.db`, `teleagent.db`).
pub fn scan_db(
    db_path: &Path,
    store: &StoreSpec,
    now_ms: i64,
    tracker: &mut TrackerState,
) -> ScanOutput {
    let Ok(parsed) = with_readonly_sqlite(db_path, |conn| {
        read_from_conn(conn, store, now_ms).map_err(|e| e.to_string())
    }) else {
        return ScanOutput::default();
    };

    let mut out = ScanOutput::default();
    for usage in parsed.usages {
        if tracker.seen_ids.insert(usage.event_key.clone()) {
            out.usages.push(usage);
        }
    }
    for session in parsed.sessions {
        let fp = format!(
            "{}:{:?}:{}:{}:{}:{}",
            session.updated_at_ms,
            session.status,
            session.title_hint.as_deref().unwrap_or(""),
            session.model.as_deref().unwrap_or(""),
            session.cwd.as_deref().unwrap_or(""),
            session.active_tools.join(",")
        );
        let key = format!("oc:sess:{}", session.session_id);
        if tracker.custom_kv.get(&key).map(String::as_str) != Some(fp.as_str()) {
            tracker.custom_kv.insert(key, fp);
            out.sessions.push(session);
        }
    }
    out
}

/// Reads sessions, active tools, and 5-token usage records directly from an open connection.
pub fn read_from_conn(
    conn: &Connection,
    store: &StoreSpec,
    now_ms: i64,
) -> rusqlite::Result<ScanOutput> {
    let tables = sql_tables(conn);
    let active_tools_by_session = load_active_tools(conn, &tables);

    let has_v2 = tables.contains("session_message");
    let msg_tables: Vec<&str> = if has_v2 {
        vec!["session_message", "message"]
    } else {
        vec!["message"]
    };

    let mut out = ScanOutput::default();
    let mut session_agg: HashMap<String, SessionDelta> = HashMap::new();

    for msg_table in msg_tables {
        if !tables.contains(msg_table) {
            continue;
        }
        let sql = build_messages_sql(conn, &tables, msg_table, has_v2, store);
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query([])?;

        while let Some(row) = rows.next()? {
            let Some(msg_id) = sql_text(row, 0).filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(raw_session) = sql_text(row, 1).filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(raw_data) = sql_text(row, 2) else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(&raw_data) else {
                continue;
            };

            let Some(at_ms) = v["time"]["created"]
                .as_f64()
                .filter(|n| n.is_finite() && *n > 0.0)
                .map(|n| n as i64)
            else {
                continue;
            };
            let completed_ms = v["time"]["completed"].as_i64().filter(|t| *t > 0);
            let updated_ms = completed_ms.unwrap_or(at_ms).max(at_ms);

            let model = v["modelID"]
                .as_str()
                .or_else(|| v["model"]["id"].as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Unknown")
                .to_string();
            let provider = v["providerID"]
                .as_str()
                .or_else(|| v["model"]["providerID"].as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let title = filter_synthetic_title(sql_text(row, 3));
            let cwd = sql_text(row, 4)
                .filter(|s| !s.is_empty())
                .or_else(|| v["path"]["root"].as_str().map(str::to_string))
                .or_else(|| v["path"]["cwd"].as_str().map(str::to_string));
            let archived = !matches!(row.get_ref(5)?, ValueRef::Null);
            let parent_id = sql_text(row, 6)
                .filter(|s| !s.is_empty())
                .map(|p| format!("{}:{p}", store.id_prefix));

            let duration_ms = reply_time(&v["finish"], &v["time"]);
            let session_id = format!("{}:{raw_session}", store.id_prefix);
            let is_local_free = provider.as_deref().is_some_and(is_local_provider_url);

            let tokens = &v["tokens"];
            if tokens.is_object() {
                let input = unsigned(&tokens["input"]);
                let output = unsigned(&tokens["output"]);
                let reasoning = unsigned(&tokens["reasoning"]);
                let cache_read = unsigned(&tokens["cache"]["read"]);
                let cache_write = unsigned(&tokens["cache"]["write"]);
                if input + output + reasoning + cache_read + cache_write > 0 {
                    let event_key =
                        make_event_key(store.kind, &session_id, Some(&msg_id), store.id_prefix, 0);
                    out.usages.push(UsageDelta { tools: Vec::new(),
                        event_key,
                        timestamp_ms: at_ms,
                        agent: store.kind,
                        session_id: session_id.clone(),
                        project: project_from_cwd(store.kind, cwd.as_deref()),
                        model: model.clone(),
                        input_tokens: input,
                        output_tokens: output,
                        reasoning_tokens: reasoning,
                        cache_read_tokens: cache_read,
                        cache_write_tokens: cache_write,
                        model_provider: provider.clone(),
                        is_local_free,
                        duration_ms,
                        context_window: None,
                        compacted: false,
                    });
                }
            }

            let tools: Vec<String> = active_tools_by_session
                .get(&raw_session)
                .map(|set| set.iter().cloned().collect())
                .unwrap_or_default();
            let has_error = !v["error"].is_null();
            let status = if archived {
                SessionStatus::Idle
            } else if has_error {
                SessionStatus::Error
            } else if !tools.is_empty()
                || (completed_ms.is_none() && (now_ms - updated_ms) <= ACTIVE_WINDOW_MS)
            {
                SessionStatus::Running
            } else {
                SessionStatus::Done
            };
            let activity = if !tools.is_empty() {
                format!("调用工具: {}", tools.join(", "))
            } else if has_error {
                format!("{} 回合出错", store.kind.label())
            } else if status == SessionStatus::Running {
                format!("{} 正在生成响应", store.kind.label())
            } else {
                format!("{} 回合已完成", store.kind.label())
            };

            let entry = session_agg.entry(session_id.clone()).or_insert_with(|| {
                SessionDelta::new(
                    store.kind,
                    session_id.clone(),
                    status,
                    activity.clone(),
                    updated_ms,
                )
            });
            if updated_ms >= entry.updated_at_ms {
                entry.updated_at_ms = updated_ms;
                entry.status = status;
                entry.activity = activity;
                if model != "Unknown" {
                    entry.model = Some(model);
                }
                if duration_ms.is_some() {
                    entry.last_duration_ms = duration_ms;
                }
                entry.active_tools = tools;
            }
            if entry.title_hint.is_none() && title.is_some() {
                entry.title_hint = title;
            }
            if entry.cwd.is_none() && cwd.is_some() {
                entry.cwd = cwd;
            }
            if entry.parent_session_id.is_none() && parent_id.is_some() {
                entry.parent_session_id = parent_id;
            }
            entry.client_surface = Some("CLI".to_string());
        }
    }

    out.sessions.extend(session_agg.into_values());
    Ok(out)
}
