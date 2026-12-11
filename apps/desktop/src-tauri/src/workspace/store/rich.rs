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
            self.chat_delta(chat, key, text, role, kind);
        } else {
            self.chat_item(chat, json!({"id": seq, "key": key, "role": role, "text": stored, "kind": kind}));
        }
        Ok(())
    }

    pub fn transcript(&self, chat: &str) -> Result<Vec<String>, String> {
        let db = self.connect()?;
        let mut statement = db.prepare("SELECT role, text FROM (SELECT role, text, seq FROM chat_message WHERE chat=?1 ORDER BY seq DESC LIMIT 40) ORDER BY seq").map_err(error)?;
        let rows = statement.query_map([chat], |row| Ok(format!("{}: {}", row.get::<_, String>(0)?, row.get::<_, String>(1)?.chars().take(2000).collect::<String>()))).map_err(error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(error)
    }

    pub fn ledger_tasks(&self, room: &str) -> Result<Vec<(String, String, String)>, String> {
        let db = self.connect()?;
        let mut statement = db.prepare(
            "SELECT t.id, c.engine, c.native FROM task t JOIN managed_chat c ON t.session='managed:' || c.id
             WHERE t.room=?1 AND c.native IS NOT NULL ORDER BY t.at DESC, t.id DESC",
        ).map_err(error)?;
        let rows = statement.query_map([room], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).map_err(error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(error)
    }

    pub fn next_checkpoint(&self, chat: &str) -> Result<u64, String> {
        let seq: i64 = self.connect()?.query_row(
            "SELECT COALESCE(MAX(message_seq),0)+1 FROM chat_checkpoint WHERE chat=?1",
            [chat],
            |row| row.get(0),
        ).map_err(error)?;
        Ok(u64::try_from(seq).unwrap_or(1))
    }

    pub fn save_checkpoint(&self, chat: &str, seq: u64, commit: &str) -> Result<(), String> {
        self.connect()?.execute(
            "INSERT INTO chat_checkpoint(id,chat,message_seq,turn_key,after_ref,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
            params![uuid::Uuid::new_v4().to_string(), chat, i64::try_from(seq).unwrap_or(i64::MAX), format!("turn-{seq}"), commit, super::time()],
        ).map_err(error)?;
        Ok(())
    }

    pub fn checkpoints(&self, chat: &str) -> Result<Vec<Value>, String> {
        super::values(&self.connect()?, "SELECT json_object('seq', message_seq, 'commit', after_ref) FROM chat_checkpoint WHERE chat=?1 ORDER BY message_seq", [chat])
    }

    #[cfg(test)]
    pub fn handoff_from(&self, chat: &str) -> Result<Option<String>, String> {
        self.connect()?.query_row("SELECT handoff_from FROM managed_chat WHERE id=?1", [chat], |row| row.get(0)).map_err(error)
    }

    pub fn set_handoff_from(&self, chat: &str, from: &str) -> Result<(), String> {
        self.connect()?.execute("UPDATE managed_chat SET handoff_from=?2 WHERE id=?1", params![chat, from]).map_err(error)?;
        Ok(())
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
