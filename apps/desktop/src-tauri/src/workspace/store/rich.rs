//! Typed chat rows and the transcript a handoff copies into the next engine.

use super::{error, Store};
use rusqlite::params;
use serde_json::{json, Value};

impl Store {
    pub fn chat_rich(&self, chat: &str, key: &str, role: &str, text: &str, kind: &str, meta: Option<&str>, append: bool) -> Result<(), String> {
        let (seq, stored): (i64, String) = self.connect()?.query_row(
            "INSERT INTO chat_message(chat,key,role,text,kind,meta_json) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(chat,key) DO UPDATE SET
               text=substr(CASE WHEN ?7 THEN chat_message.text || excluded.text ELSE excluded.text END,1,150000),
               kind=excluded.kind,
               meta_json=COALESCE(excluded.meta_json, chat_message.meta_json)
             RETURNING seq, text",
            params![chat, key, role, text, kind, meta, append],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).map_err(error)?;
        if append {
            self.chat_delta(chat, key, text);
        } else {
            self.chat_item(chat, json!({"id": seq, "key": key, "role": role, "text": stored, "kind": kind}));
        }
        Ok(())
    }

    pub fn transcript(&self, chat: &str) -> Result<Vec<String>, String> {
        let db = self.connect()?;
        let mut statement = db.prepare("SELECT role, text FROM chat_message WHERE chat=?1 ORDER BY seq LIMIT 40").map_err(error)?;
        let rows = statement.query_map([chat], |row| Ok(format!("{}: {}", row.get::<_, String>(0)?, row.get::<_, String>(1)?.chars().take(2000).collect::<String>()))).map_err(error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(error)
    }

    pub fn ledger_tasks(&self, room: &str) -> Result<Vec<(String, String, String)>, String> {
        let db = self.connect()?;
        let mut statement = db.prepare(
            "SELECT t.id, c.engine, c.native FROM task t JOIN managed_chat c ON t.session='managed:' || c.id
             WHERE t.room=?1 AND c.native IS NOT NULL",
        ).map_err(error)?;
        let rows = statement.query_map([room], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).map_err(error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(error)
    }

    pub fn chat_label(&self, chat: &str) -> Result<(String, String, String), String> {
        self.connect()?.query_row("SELECT name, cwd, engine FROM managed_chat WHERE id=?1", [chat], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).map_err(error)
    }
}

pub fn review_lines(comments: &[Value]) -> String {
    let mut text = String::from("Review comments:\n");
    for comment in comments {
        if comment["resolved"].as_i64() == Some(1) {
            continue;
        }
        let file = comment["file"].as_str().unwrap_or("file");
        let line = comment["line"].as_i64().unwrap_or(0);
        let body = comment["body"].as_str().unwrap_or("").chars().take(2000).collect::<String>();
        text.push_str(&format!("- {file}:{line}\n  {body}\n"));
    }
    text
}
