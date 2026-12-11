use super::{error, time, values, Store};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS room_policy(room TEXT PRIMARY KEY REFERENCES room(id),
        commander TEXT REFERENCES bot(id), paused INTEGER NOT NULL DEFAULT 0,
        parallel INTEGER NOT NULL DEFAULT 2 CHECK(parallel BETWEEN 1 AND 4));
    CREATE TABLE IF NOT EXISTS delegation(child TEXT PRIMARY KEY REFERENCES task(id),
        parent TEXT NOT NULL REFERENCES task(id), notice TEXT NOT NULL DEFAULT 'pending');
    CREATE INDEX IF NOT EXISTS delegation_parent ON delegation(parent);
    CREATE TABLE IF NOT EXISTS acknowledged_failure(task TEXT PRIMARY KEY REFERENCES task(id));
";

fn member_exists(db: &Connection, room: &str, member: &str) -> Result<bool, String> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM bot WHERE id=?1 AND room=?2 AND archived=0)",
        [member, room],
        |row| row.get(0),
    )
    .map_err(error)
}

pub(super) fn policy(db: &Connection, room: &str) -> Result<Value, String> {
    db.query_row("SELECT commander,paused,parallel,commander_prompt,daily_budget_usd,task_budget_usd FROM room_policy WHERE room=?1", [room], |row| {
        Ok(json!({"commander":row.get::<_,Option<String>>(0)?,"paused":row.get::<_,bool>(1)?,"parallel":row.get::<_,u8>(2)?,
            "commanderPrompt":row.get::<_,Option<String>>(3)?,"dailyBudget":row.get::<_,Option<f64>>(4)?,"taskBudget":row.get::<_,Option<f64>>(5)?}))
    }).optional().map_err(error).map(|row| row.unwrap_or_else(|| json!({"commander":null,"paused":false,"parallel":2,"commanderPrompt":null,"dailyBudget":null,"taskBudget":null})))
}

pub(super) fn has_unfinished_children(db: &Connection, task: &str, session: &str) -> Result<bool, String> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM delegation d JOIN task c ON c.id=d.child JOIN task p ON p.id=d.parent
        WHERE p.id=?1 AND p.session=?2 AND c.status NOT IN ('completed','cancelled','closed','failed'))",
        [task, session],
        |row| row.get(0),
    )
    .map_err(error)
}

pub(crate) struct Notice {
    pub child: String,
    pub parent: String,
    pub session: String,
    pub root: String,
    pub member: String,
    pub status: String,
    pub summary: Option<String>,
}

impl Store {
    pub fn update_policy(
        &self,
        room: &str,
        commander: Option<&str>,
        paused: bool,
        parallel: u8,
    ) -> Result<(), String> {
        let db = self.connect()?;
        if let Some(member) = commander {
            if !member_exists(&db, room, member)? {
                return Err("Select a commander from this group.".into());
            }
        }
        if !(1..=16).contains(&parallel) {
            return Err("Choose one to sixteen active tasks.".into());
        }
        db.execute(
            "INSERT INTO room_policy(room,commander,paused,parallel) VALUES (?1,?2,?3,?4) ON CONFLICT(room) DO UPDATE SET
            commander=excluded.commander,paused=excluded.paused,parallel=excluded.parallel",
            params![room, commander, paused, parallel],
        )
        .map_err(error)?;
        Ok(())
    }

    pub fn peers(&self, task: &str, actor: &str) -> Result<Value, String> {
        let db = self.connect()?;
        let room = authorized_task(&db, task, actor)?;
        let members = values(&db,"SELECT json_object('id',id,'name',name,'commander',id IS
            (SELECT commander FROM room_policy WHERE room=?1)) FROM bot WHERE room=?1 AND session<>?2 AND archived=0 ORDER BY name",[&room,actor])?;
        Ok(json!({"taskId":task,"roomId":room,"members":members}))
    }

    pub fn task_for_actor(&self, task: &str, actor: &str) -> Result<Value, String> {
        let db = self.connect()?;
        let summary = values(
            &db,
            "SELECT json_object('id',id,'status',status,'prompt',prompt,'result',result)
            FROM task WHERE id=?1 AND session=?2",
            [task, actor],
        )?
        .into_iter()
        .next()
        .ok_or("This task is not assigned to this session.")?;
        let children = values(&db,"SELECT json_object('id',c.id,'status',c.status,'prompt',c.prompt,'result',c.result,'detail',c.detail,'member',b.name)
            FROM delegation d JOIN task c ON c.id=d.child JOIN bot b ON b.id=c.bot WHERE d.parent=?1 ORDER BY c.at,c.id",[task])?;
        Ok(json!({"task":summary,"children":children}))
    }

    pub fn delegate(
        &self,
        parent: &str,
        actor: &str,
        member: &str,
        prompt: &str,
        request: &str,
    ) -> Result<(), String> {
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let existing: Option<bool> = tx
            .query_row(
                "SELECT d.parent=?2 AND p.session=?3 AND c.bot=?4 AND c.prompt=?5 FROM task c
            LEFT JOIN delegation d ON d.child=c.id LEFT JOIN task p ON p.id=d.parent WHERE c.id=?1",
                params![request, parent, actor, member, prompt],
                |row| row.get::<_, Option<bool>>(0),
            )
            .optional()
            .map_err(error)?
            .map(|same| same.unwrap_or(false));
        if let Some(same) = existing {
            return if same {
                Ok(())
            } else {
                Err("This request id already names different work.".into())
            };
        }
        let room = authorized_task(&tx, parent, actor)?;
        let destination: String = tx
            .query_row(
                "SELECT session FROM bot WHERE id=?1 AND room=?2 AND archived=0",
                [member, &room],
                |row| row.get(0),
            )
            .optional()
            .map_err(error)?
            .ok_or("Select a member of this task's group.")?;
        let (depth, repeats): (u8, bool) = tx
            .query_row(
                "WITH RECURSIVE lineage(id,depth) AS (SELECT ?1,0
            UNION ALL SELECT d.parent,l.depth+1 FROM delegation d JOIN lineage l ON d.child=l.id)
            SELECT MAX(depth),MAX(session=?2) FROM lineage JOIN task t USING(id)",
                [parent, &destination],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(error)?;
        if repeats || depth >= 3 {
            return Err("This assignment would repeat an ancestor or exceed three delegation levels.".into());
        }
        let cycle: bool = tx.query_row("WITH RECURSIVE waits(a,b) AS (
            SELECT p.session,c.session FROM delegation d JOIN task p ON p.id=d.parent JOIN task c ON c.id=d.child
            WHERE p.status IN ('dispatching','waiting','sent','uncertain','needs_input') AND c.status NOT IN ('completed','failed','cancelled','closed')
            ), reachable(session) AS (SELECT ?1 UNION SELECT w.b FROM waits w JOIN reachable r ON w.a=r.session)
            SELECT EXISTS(SELECT 1 FROM reachable WHERE session=?2)",[&destination,actor],|row|row.get(0)).map_err(error)?;
        if cycle {
            return Err("The recipient is already waiting on work from this conversation.".into());
        }
        let count: u32 = tx
            .query_row("SELECT COUNT(*) FROM delegation WHERE parent=?1", [parent], |row| {
                row.get(0)
            })
            .map_err(error)?;
        if count >= 8 {
            return Err("This task already has eight delegated tasks.".into());
        }
        tx.execute(
            "INSERT INTO task(id,room,bot,session,prompt,status,at) VALUES(?1,?2,?3,?4,?5,'queued',?6)",
            params![request, room, member, destination, prompt, time()],
        )
        .map_err(error)?;
        tx.execute("INSERT INTO delegation(child,parent) VALUES(?1,?2)", [request, parent])
            .map_err(error)?;
        tx.commit().map_err(error)
    }

    pub fn claim_notice(&self) -> Result<Option<Notice>, String> {
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let notice = tx.query_row("SELECT c.id,p.id,p.session,pr.root,b.name,c.status,COALESCE(c.result,c.detail)
            FROM delegation d JOIN task c ON c.id=d.child JOIN task p ON p.id=d.parent
            JOIN room r ON r.id=p.room JOIN project pr ON pr.id=r.project JOIN bot b ON b.id=c.bot
            LEFT JOIN room_policy rp ON rp.room=r.id
            WHERE d.notice='pending' AND COALESCE(rp.paused,0)=0
                AND NOT EXISTS(SELECT 1 FROM managed_chat mc WHERE p.session='managed:' || mc.id AND mc.status IN ('running','approval','stopping'))
                AND c.status IN ('completed','failed','closed','cancelled') AND p.status IN ('waiting','sent','uncertain','needs_input')
            ORDER BY c.at,c.rowid LIMIT 1", [], |r| Ok(Notice{
                child:r.get(0)?,parent:r.get(1)?,session:r.get(2)?,root:r.get(3)?,member:r.get(4)?,status:r.get(5)?,summary:r.get(6)?
            })).optional().map_err(error)?;
        if let Some(notice) = &notice {
            tx.execute("UPDATE delegation SET notice='sending' WHERE child=?1", [&notice.child])
                .map_err(error)?;
        }
        tx.commit().map_err(error)?;
        Ok(notice)
    }

    pub fn finish_notice(&self, child: &str, status: &str) -> Result<(), String> {
        self.connect()?
            .execute(
                "UPDATE delegation SET notice=?2 WHERE child=?1 AND notice='sending'",
                [child, status],
            )
            .map_err(error)?;
        Ok(())
    }

    pub fn retry_offline(&self, room: &str, task: &str) -> Result<(), String> {
        let changed = self
            .connect()?
            .execute(
                "UPDATE task SET status='queued',detail=NULL WHERE id=?1 AND room=?2 AND status='offline'",
                [task, room],
            )
            .map_err(error)?;
        if changed == 0 {
            return Err("Only a task that was never sent can be retried here.".into());
        }
        Ok(())
    }

    pub fn attention(&self, activities: &HashMap<String, &'static str>) -> Result<Vec<Value>, String> {
        let db = self.connect()?;
        let rows = values(&db,"SELECT json_object('id',t.id,'room',r.id,'roomName',r.name,'project',p.name,'session',t.session,
            'botId',t.bot,'bot',b.name,'text',t.prompt,'status',t.status,'result',t.result,'detail',t.detail)
            FROM task t JOIN room r ON r.id=t.room JOIN project p ON p.id=r.project JOIN bot b ON b.id=t.bot
            WHERE t.status IN ('offline','uncertain','failed','needs_input','sent','waiting')
                AND NOT EXISTS(SELECT 1 FROM acknowledged_failure a WHERE a.task=t.id) ORDER BY t.at DESC LIMIT 500",[])?;
        Ok(rows
            .into_iter()
            .filter_map(|mut row| {
                if matches!(row["status"].as_str(), Some("sent" | "waiting")) {
                    let activity = activities.get(row["session"].as_str()?)?;
                    row["status"] = json!(*activity);
                }
                Some(row)
            })
            .take(75)
            .collect())
    }

    pub fn acknowledge_failure(&self, task: &str) -> Result<(), String> {
        self.connect()?.execute("INSERT OR IGNORE INTO acknowledged_failure SELECT id FROM task WHERE id=?1 AND status='failed'", [task]).map_err(error)?;
        Ok(())
    }
}

fn authorized_task(db: &Connection, task: &str, actor: &str) -> Result<String, String> {
    db.query_row("SELECT room FROM task WHERE id=?1 AND session=?2 AND status IN ('dispatching','waiting','sent','uncertain','needs_input')",
        [task,actor], |row| row.get(0)).optional().map_err(error)?.ok_or_else(|| "This conversation has no active assignment with that id.".into())
}
