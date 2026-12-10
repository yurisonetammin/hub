use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde_json::Value;

use super::{error, id, time, values, Store};

pub struct Queued {
    pub request: String,
    pub text: String,
}

impl Store {
    pub fn enqueue(&self, chat: &str, request: &str, text: &str, mode: &str) -> Result<(), String> {
        self.connect()?.execute(
            "INSERT INTO chat_queue(id,chat,request,text,mode,created_at) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(chat,request) DO UPDATE SET text=excluded.text, mode=excluded.mode",
            params![id(), chat, request, text, mode, time()],
        ).map_err(error)?;
        self.poke();
        Ok(())
    }

    pub fn cancel_queued(&self, chat: &str, queue_id: &str) -> Result<(), String> {
        let changed = self.connect()?.execute("DELETE FROM chat_queue WHERE chat=?1 AND id=?2", [chat, queue_id]).map_err(error)?;
        if changed == 0 {
            return Err("That queued message is no longer waiting.".into());
        }
        self.poke();
        Ok(())
    }

    pub fn queued(&self, chat: &str) -> Result<Vec<Value>, String> {
        values(&self.connect()?, "SELECT json_object('id',id,'request',request,'text',text,'mode',mode,'at',created_at)
            FROM chat_queue WHERE chat=?1 ORDER BY created_at", [chat])
    }

    pub fn pop_queue(&self, chat: &str) -> Result<Option<Queued>, String> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let row: Option<(String, String, String)> = tx.query_row(
            "SELECT id,request,text FROM chat_queue WHERE chat=?1 ORDER BY created_at,rowid LIMIT 1",
            [chat],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).optional().map_err(error)?;
        let Some((queue_id, request, text)) = row else {
            return Ok(None);
        };
        tx.execute("DELETE FROM chat_queue WHERE id=?1", [&queue_id]).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(Some(Queued { request, text }))
    }
}
