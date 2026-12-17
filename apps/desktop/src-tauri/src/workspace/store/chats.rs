use super::{error, id, values, Store};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};

pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS managed_chat(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES room(id),
        name TEXT NOT NULL, cwd TEXT NOT NULL, native TEXT UNIQUE,
        status TEXT NOT NULL DEFAULT 'idle', detail TEXT, approval TEXT, engine TEXT NOT NULL DEFAULT 'codex');
    CREATE TABLE IF NOT EXISTS chat_message(seq INTEGER PRIMARY KEY, chat TEXT NOT NULL REFERENCES managed_chat(id),
        key TEXT NOT NULL, role TEXT NOT NULL, text TEXT NOT NULL, UNIQUE(chat,key));
";

#[derive(Clone)]
pub(crate) struct Chat {
    pub native: Option<String>,
    pub cwd: String,
    pub room: String,
    pub engine: String,
    pub model: Option<String>,
    pub reasoning: Option<String>,
    pub sandbox: String,
    pub approval: String,
    pub system_prompt: Option<String>,
}

impl Store {
    pub fn create_chat(
        &self,
        room: &str,
        name: &str,
        cwd: &str,
        engine: &str,
    ) -> Result<String, String> {
        let chat = id();
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        tx.execute(
            "INSERT INTO managed_chat(id,room,name,cwd,engine) VALUES(?1,?2,?3,?4,?5)",
            params![chat, room, name, cwd, engine],
        )
        .map_err(error)?;
        tx.execute("INSERT INTO bot(id,room,session,name) VALUES(?1,?2,?3,?4)",
            params![id(),room,format!("managed:{chat}"),name])
            .map_err(|err| if matches!(err, rusqlite::Error::SqliteFailure(code, _) if code.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE) {
                "Choose a unique member name in this group.".into()
            } else { error(err) })?;
        tx.commit().map_err(error)?;
        self.touch_room(room);
        Ok(chat)
    }

    pub fn save_chat_prefs(
        &self,
        chat: &str,
        model: Option<&str>,
        reasoning: Option<&str>,
        sandbox: &str,
        approval: &str,
    ) -> Result<(), String> {
        self.connect()?.execute(
            "UPDATE managed_chat SET model=?2, reasoning_effort=?3, sandbox_mode=?4, approval_policy=?5 WHERE id=?1",
            params![chat, model, reasoning, sandbox, approval],
        ).map_err(error)?;
        Ok(())
    }

    pub fn chats(&self, room: &str) -> Result<Vec<Value>, String> {
        values(&self.connect()?,"SELECT json_object('id',id,'name',name,'native',native,'cwd',cwd,'status',status,'engine',engine)
            FROM managed_chat WHERE room=?1 AND NOT EXISTS(SELECT 1 FROM bot WHERE session='managed:' || managed_chat.id AND archived=1) ORDER BY rowid DESC",[room])
    }

    pub fn chat(&self, chat: &str) -> Result<Chat, String> {
        self.connect()?
            .query_row(
                "SELECT native,cwd,room,engine,model,reasoning_effort,sandbox_mode,approval_policy,system_prompt FROM managed_chat WHERE id=?1",
                [chat],
                |r| {
                    Ok(Chat {
                        native: r.get(0)?,
                        cwd: r.get(1)?,
                        room: r.get(2)?,
                        engine: r.get(3)?,
                        model: r.get(4)?,
                        reasoning: r.get(5)?,
                        sandbox: r.get::<_, Option<String>>(6)?.unwrap_or_else(|| "workspace-write".into()),
                        approval: r.get::<_, Option<String>>(7)?.unwrap_or_else(|| "on-request".into()),
                        system_prompt: r.get(8)?,
                    })
                },
            )
            .optional()
            .map_err(error)?
            .ok_or_else(|| "This managed conversation was removed.".into())
    }

    pub fn chat_snapshot(&self, chat: &str) -> Result<Value, String> {
        let mut db = self.connect()?;
        let tx = db.transaction().map_err(error)?;
        let mut state = values(&tx,"SELECT json_object('id',id,'name',name,'native',native,'cwd',cwd,'status',status,'detail',detail,
          'approval',json(approval),'engine',engine,'model',model,'reasoning',reasoning_effort,'sandbox',sandbox_mode,'approvalPolicy',approval_policy)
          FROM managed_chat WHERE id=?1",[chat])?.into_iter().next().ok_or("This managed conversation was removed.")?;
        state["messages"] = json!(values(
            &tx,
            "SELECT json_object('id',seq,'key',key,'role',role,'text',text,'kind',COALESCE(kind,'text')) FROM
            (SELECT * FROM chat_message WHERE chat=?1 ORDER BY seq DESC LIMIT 350) ORDER BY seq",
            [chat]
        )?);
        drop(tx);
        state["queued"] = json!(self.queued(chat)?);
        state["eventSeq"] = json!(self.event_seq());
        Ok(state)
    }

    pub fn chat_waiting_for_user(&self, chat: &str) -> Result<Option<String>, String> {
        self.connect()?.query_row("SELECT id FROM task WHERE session=?1 AND status='needs_input' ORDER BY at DESC LIMIT 1",
            [format!("managed:{chat}")],|row|row.get(0)).optional().map_err(error)
    }

    pub fn reserve_chat_prompt(
        &self,
        chat: &str,
        request: &str,
        prompt: &str,
        task: Option<&str>,
    ) -> Result<bool, String> {
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let prior: Option<String> = tx
            .query_row(
                "SELECT text FROM chat_message WHERE chat=?1 AND key=?2 AND role='user'",
                [chat, request],
                |r| r.get(0),
            )
            .optional()
            .map_err(error)?;
        if let Some(prior) = prior {
            if prior != prompt {
                return Err("The request id already has a different prompt.".into());
            }
            return Ok(false);
        }
        let changed = tx
            .execute(
                "UPDATE managed_chat SET status='running',detail=NULL,approval=NULL
            WHERE id=?1 AND status IN ('idle','failed','interrupted')",
                [chat],
            )
            .map_err(error)?;
        if changed == 0 {
            return Err("This conversation already has an active turn.".into());
        }
        let seq: i64 = tx
            .query_row(
                "INSERT INTO chat_message(chat,key,role,text) VALUES (?1,?2,'user',?3) RETURNING seq",
                [chat, request, prompt],
                |row| row.get(0),
            )
            .map_err(error)?;
        if let Some(task) = task {
            tx.execute(
                "UPDATE task SET status='sent' WHERE id=?1 AND session=?2
                AND (status='dispatching' OR (status='needs_input' AND ?3))",
                params![
                    task,
                    format!("managed:{chat}"),
                    !request.starts_with("wb-result-")
                ],
            )
            .map_err(error)?;
        }
        tx.commit().map_err(error)?;
        self.chat_item(chat, json!({"id": seq, "key": request, "role": "user", "text": prompt}));
        self.chat_phase(chat, "running", None, None);
        if let Some(task) = task {
            self.task_event(task);
        }
        Ok(true)
    }

    pub fn bind_chat(&self, chat: &str, native: &str) -> Result<(), String> {
        let count = self
            .connect()?
            .execute(
                "UPDATE managed_chat SET native=?2 WHERE id=?1 AND (native IS NULL OR native=?2)",
                [chat, native],
            )
            .map_err(error)?;
        if count != 1 {
            return Err("The provider returned a different conversation id.".into());
        }
        Ok(())
    }

    pub fn chat_message(
        &self,
        chat: &str,
        key: &str,
        role: &str,
        text: &str,
        append: bool,
    ) -> Result<(), String> {
        let (seq, stored): (i64, String) = self.connect()?.query_row(
            "INSERT INTO chat_message(chat,key,role,text) VALUES(?1,?2,?3,?4)
             ON CONFLICT(chat,key) DO UPDATE SET text=substr(CASE WHEN ?5 THEN chat_message.text || excluded.text ELSE excluded.text END,1,150000)
             RETURNING seq, text",
            params![chat, key, role, text, append],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).map_err(error)?;
        if append {
            self.chat_delta(chat, key, text, role, "text");
        } else {
            self.chat_item(chat, json!({"id": seq, "key": key, "role": role, "text": stored}));
        }
        if role == "assistant" && !text.is_empty() { crate::hud_attention::note_progress(chat, key); }
        Ok(())
    }

    pub fn chat_state(
        &self,
        chat: &str,
        status: &str,
        detail: Option<&str>,
        approval: Option<&Value>,
    ) -> Result<(), String> {
        self.connect()?
            .execute(
                "UPDATE managed_chat SET status=?2,detail=?3,approval=?4 WHERE id=?1",
                params![chat, status, detail, approval.map(Value::to_string)],
            )
            .map_err(error)?;
        self.chat_phase(chat, status, detail, approval);
        Ok(())
    }

    pub fn finish_managed_task(
        &self,
        task: &str,
        chat: &str,
        request: &str,
        state: &str,
        detail: Option<&str>,
    ) -> Result<(), String> {
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let actor = format!("managed:{chat}");
        let (status, summary) = match state {
            "idle" => {
                if super::coordination::has_unfinished_children(&tx, task, &actor)? {
                    return Ok(());
                }
                let delivered_child = request.strip_prefix("wb-result-").unwrap_or("");
                let has_pending_result: bool = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM delegation WHERE parent=?1 AND child<>?2
                        AND notice IN ('pending','sending'))",
                        params![task, delivered_child],
                        |row| row.get(0),
                    )
                    .map_err(error)?;
                if has_pending_result {
                    return Ok(());
                }
                let reply: Option<String> = tx.query_row("SELECT text FROM chat_message
                    WHERE chat=?1 AND role='assistant' AND substr(key,1,length(?2)+1)=?2 || ':' ORDER BY seq DESC LIMIT 1",
                    params![chat,request],|row|row.get(0)).optional().map_err(error)?;
                match reply {
                    Some(reply) => ("completed", reply.chars().take(24000).collect()),
                    None => ("failed", "The managed turn ended without a reply.".into()),
                }
            }
            "interrupted" => (
                "cancelled",
                detail.unwrap_or("The managed turn was stopped.").to_owned(),
            ),
            _ => (
                "failed",
                detail.unwrap_or("The managed turn failed.").to_owned(),
            ),
        };
        let changed = tx.execute("UPDATE task SET status=?3,result=?4,detail=NULL WHERE id=?1 AND session=?2 AND status='sent'",
            params![task,actor,status,summary]).map_err(error)?;
        if changed > 0 && status != "completed" {
            super::cancel_unsent_children(&tx, task)?;
        }
        tx.commit().map_err(error)?;
        if changed > 0 {
            self.task_event(task);
        }
        Ok(())
    }
}
