use crate::agents::opencode::StoreSpec;
use rusqlite::{types::ValueRef, Connection};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};

pub fn sql_tables(conn: &Connection) -> HashSet<String> {
    let mut out = HashSet::new();
    if let Ok(mut stmt) = conn.prepare("SELECT name FROM sqlite_master WHERE type='table'") {
        if let Ok(mut rows) = stmt.query([]) {
            while let Ok(Some(row)) = rows.next() {
                if let Ok(name) = row.get::<_, String>(0) {
                    out.insert(name);
                }
            }
        }
    }
    out
}

pub fn sql_columns(conn: &Connection, table: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let sql = format!("PRAGMA table_info({table})");
    if let Ok(mut stmt) = conn.prepare(&sql) {
        if let Ok(mut rows) = stmt.query([]) {
            while let Ok(Some(row)) = rows.next() {
                if let Ok(name) = row.get::<_, String>(1) {
                    out.insert(name);
                }
            }
        }
    }
    out
}

pub fn sql_text(row: &rusqlite::Row<'_>, idx: usize) -> Option<String> {
    match row.get_ref(idx).ok()? {
        ValueRef::Text(b) => std::str::from_utf8(b).ok().map(str::to_string),
        ValueRef::Blob(b) => std::str::from_utf8(b).ok().map(str::to_string),
        _ => None,
    }
}

/// Builds the SELECT statement for `session_message` (v2) or `message` (v1),
/// applying `json_valid`, copy-prefix filtering (Kilo), and import-table exclusions (MiMo Code).
pub fn build_messages_sql(
    conn: &Connection,
    tables: &HashSet<String>,
    msg_table: &str,
    has_v2: bool,
    store: &StoreSpec,
) -> String {
    let title_table = if msg_table == "session_message" {
        ["session_v2", "session"]
    } else {
        ["session", "session_v2"]
    }
    .into_iter()
    .find(|t| tables.contains(*t));

    let s_cols = title_table
        .map(|t| sql_columns(conn, t))
        .unwrap_or_default();
    let col = |name: &str| -> String {
        if s_cols.contains(name) {
            format!("s.{name}")
        } else {
            "NULL".to_string()
        }
    };
    let mut title_expr = col("title");
    if s_cols.contains("title") && s_cols.contains("title_source") {
        title_expr = "CASE WHEN s.title_source='fallback' THEN NULL ELSE s.title END".into();
    }
    let dir_expr = col("directory");
    let archived_expr = col("time_archived");
    let parent_expr = col("parent_id");

    let mut filter = if msg_table == "session_message" {
        "json_valid(m.data) AND m.type='assistant'".to_string()
    } else if has_v2 {
        "json_valid(m.data) AND json_extract(m.data,'$.role')='assistant' \
         AND m.session_id NOT IN (SELECT session_id FROM session_message WHERE type='assistant' AND session_id IS NOT NULL)"
            .to_string()
    } else {
        "json_valid(m.data) AND json_extract(m.data,'$.role')='assistant'".to_string()
    };

    if let Some(prefix) = store.copies_prefix {
        filter.push_str(&format!(
            " AND IFNULL(substr(m.session_id,1,{}),'')<>'{prefix}'",
            prefix.len()
        ));
    }

    for imp_table in store.import_tables.iter().filter(|t| tables.contains(**t)) {
        let imp_cols = sql_columns(conn, imp_table);
        if !imp_cols.contains("session_id") {
            continue;
        }
        if imp_cols.contains("message_ids") {
            filter.push_str(&format!(
                " AND m.id NOT IN (SELECT j.value FROM {imp_table} i, json_each(i.message_ids) j WHERE json_valid(i.message_ids)) \
                 AND m.session_id NOT IN (SELECT session_id FROM {imp_table} WHERE message_ids IS NULL OR NOT json_valid(message_ids))"
            ));
        } else {
            filter.push_str(&format!(
                " AND m.session_id NOT IN (SELECT session_id FROM {imp_table})"
            ));
        }
    }

    let join = title_table
        .map(|t| format!("LEFT JOIN {t} s ON s.id=m.session_id"))
        .unwrap_or_default();

    format!(
        "SELECT m.id, m.session_id, m.data, {title_expr}, {dir_expr}, {archived_expr}, {parent_expr} \
         FROM {msg_table} m {join} WHERE {filter} ORDER BY m.rowid ASC"
    )
}

/// Reads active running/pending tool names per session from OpenCode's `part` table.
pub fn load_active_tools(
    conn: &Connection,
    tables: &HashSet<String>,
) -> HashMap<String, BTreeSet<String>> {
    let mut map: HashMap<String, BTreeSet<String>> = HashMap::new();
    if !tables.contains("part") {
        return map;
    }
    let cols = sql_columns(conn, "part");
    if !cols.contains("session_id") || !cols.contains("data") {
        return map;
    }
    let sql = "SELECT session_id, data FROM part WHERE json_valid(data) \
               AND json_extract(data,'$.type')='tool' \
               AND json_extract(data,'$.state.status') IN ('running','pending')";
    if let Ok(mut stmt) = conn.prepare(sql) {
        if let Ok(mut rows) = stmt.query([]) {
            while let Ok(Some(row)) = rows.next() {
                let Some(sid) = sql_text(row, 0) else {
                    continue;
                };
                let Some(raw) = sql_text(row, 1) else {
                    continue;
                };
                if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                    if let Some(tool) = v["tool"].as_str().filter(|s| !s.is_empty()) {
                        map.entry(sid).or_default().insert(tool.to_string());
                    }
                }
            }
        }
    }
    map
}
