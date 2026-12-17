use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use std::{path::{Path, PathBuf}, time::Duration};
use uuid::Uuid;

mod coordination;
mod chats;
mod attention;
mod media;
pub(super) mod media_options;
mod projects;
mod migrations;
mod members;
mod rules;
mod queue;
pub(crate) mod budget_gate;
pub(crate) mod rich;
mod delivery;
mod inbox;
mod publish;
mod sidebar;
mod focus;
pub(super) use chats::Chat;
pub(super) use media::MediaJob;
pub(super) use coordination::Notice;

#[derive(Clone)]
pub(super) struct Store(pub PathBuf, pub super::runtime::HookSlot);

pub(super) struct Dispatch {
    pub id: String,
    pub session: String,
    pub root: String,
    pub prompt: String,
    pub commander: bool,
    pub room: String,
    pub role_prompt: Option<String>,
    pub commander_prompt: Option<String>,
    pub read_only: bool,
}

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS project(id TEXT PRIMARY KEY, root TEXT NOT NULL UNIQUE, name TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS room(id TEXT PRIMARY KEY, project TEXT NOT NULL REFERENCES project(id),
        name TEXT NOT NULL, UNIQUE(project, name));
    CREATE TABLE IF NOT EXISTS bot(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES room(id),
        session TEXT NOT NULL, name TEXT NOT NULL, UNIQUE(room, session), UNIQUE(room, name));
    CREATE TABLE IF NOT EXISTS message(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES room(id),
        text TEXT NOT NULL, at INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS task(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES room(id),
        bot TEXT NOT NULL REFERENCES bot(id), session TEXT NOT NULL, prompt TEXT NOT NULL,
        status TEXT NOT NULL, transport TEXT, detail TEXT, result TEXT, at INTEGER NOT NULL);
    CREATE INDEX IF NOT EXISTS task_queue ON task(status, at);
    CREATE TABLE IF NOT EXISTS last_room(singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
        room TEXT NOT NULL REFERENCES room(id));
";

impl Store {
    pub fn initialize(path: PathBuf) -> Result<Self, String> {
        let store = Self(path, super::runtime::slot());
        let db = store.connect()?;
        let coordination = coordination::SCHEMA;
        let chats = chats::SCHEMA;
        let media = media::SCHEMA;
        db.execute_batch(&format!("PRAGMA journal_mode=WAL; BEGIN IMMEDIATE; {SCHEMA} {coordination} {chats} {media}
            UPDATE task SET status='uncertain', detail='Agent HUD restarted during delivery.' WHERE status='dispatching';
            UPDATE delegation SET notice='uncertain' WHERE notice='sending';
            UPDATE managed_chat SET status='interrupted', approval=NULL, detail='Agent HUD restarted during this turn.'
                WHERE status IN ('running','approval','stopping');
            UPDATE task SET status='uncertain',detail='Agent HUD restarted during a managed turn.'
                WHERE status='sent' AND EXISTS(SELECT 1 FROM managed_chat c WHERE task.session='managed:' || c.id AND c.status='interrupted')
                AND NOT EXISTS(SELECT 1 FROM delegation d JOIN task child ON child.id=d.child WHERE d.parent=task.id
                  AND child.status NOT IN ('completed','failed','cancelled','closed'));
            UPDATE media_job SET state='uncertain',detail='Agent HUD restarted during submission.' WHERE state='submitting';
            UPDATE task SET status='uncertain',detail='Agent HUD restarted during media submission.'
                WHERE session LIKE 'media:%' AND status='sent'
                    AND EXISTS(SELECT 1 FROM media_job j WHERE j.origin=task.id AND j.state='uncertain');
            COMMIT;" )).map_err(error)?;
        let has_engine: bool=db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('managed_chat') WHERE name='engine')",[],|row|row.get(0)).map_err(error)?;
        if !has_engine {db.execute("ALTER TABLE managed_chat ADD COLUMN engine TEXT NOT NULL DEFAULT 'codex'",[]).map_err(error)?;}
        migrations::apply(&db)?;
        Ok(store)
    }

    pub(super) fn connect(&self) -> Result<Connection, String> {
        let db = Connection::open(&self.0).map_err(error)?;
        db.busy_timeout(Duration::from_secs(3)).map_err(error)?;
        db.pragma_update(None, "foreign_keys", true).map_err(error)?;
        Ok(db)
    }

    pub(super) fn poke(&self) {
        if let Some(hooks) = self.1.get() {
            hooks.notify.notify_one();
        }
    }

    pub(super) fn emit(&self, event: super::events::WorkspaceEvent) {
        if let Some(hooks) = self.1.get() {
            hooks.bus.emit(event);
        }
    }

    pub fn snapshot(&self, requested: Option<&str>) -> Result<Value, String> {
        let mut db = self.connect()?;
        let db = db.transaction().map_err(error)?;
        let selected: Option<String> = match requested {
            Some(id) => db.query_row("SELECT id FROM room WHERE id=?1", [id], |r| r.get(0)).optional().map_err(error)?,
            None => db.query_row("SELECT room FROM last_room WHERE singleton=1", [], |r| r.get(0)).optional().map_err(error)?,
        };
        let projects = values(&db, "SELECT json_object('id',p.id,'name',p.name,'root',p.root,'rooms',
            (SELECT json_group_array(json_object('id',r.id,'name',r.name)) FROM room r WHERE r.project=p.id))
            FROM project p ORDER BY p.name COLLATE NOCASE", [])?;
        let (members, items) = if let Some(room) = selected.as_deref() {
            (values(&db, "SELECT json_object('id',b.id,'session',b.session,'name',b.name,'engine',c.engine,'roleId',b.role_id) FROM bot b
                LEFT JOIN managed_chat c ON b.session='managed:' || c.id WHERE b.room=?1 AND b.archived=0 ORDER BY b.name COLLATE NOCASE", [room])?,
            values(&db, "SELECT entry FROM (SELECT at, id, json_object('kind','message','id',id,'text',text,'at',at) entry FROM message WHERE room=?1
                UNION ALL SELECT t.at,t.id,json_object('kind','task','id',t.id,'text',t.prompt,'at',t.at,'bot',b.name,'botId',b.id,
                    'status',t.status,'detail',t.detail,'result',t.result,'costUsd',t.cost_usd,'tokensIn',t.tokens_in,
                    'tokensOut',t.tokens_out,'tokensCache',t.tokens_cache,'parent',d.parent,'notice',d.notice,
                    'children',(SELECT json_group_array(json_object('id',c.id,'text',c.prompt,'status',c.status,'bot',cb.name))
                         FROM delegation cd JOIN task c ON c.id=cd.child JOIN bot cb ON cb.id=c.bot WHERE cd.parent=t.id))
                FROM task t JOIN bot b ON b.id=t.bot LEFT JOIN delegation d ON d.child=t.id WHERE t.room=?1
                ORDER BY at DESC,id DESC LIMIT 250) ORDER BY at,id", [room])?)
        } else { (Vec::new(), Vec::new()) };
        let policy = selected.as_deref().map(|room| coordination::policy(&db, room)).transpose()?;
        Ok(json!({"projects":projects,"room":selected,"members":members,"items":items,"policy":policy}))
    }

    pub fn select_room(&self, room: &str) -> Result<(), String> {
        remember(&self.connect()?, room)?;
        self.touch_room(room);
        Ok(())
    }

    pub fn transport_tasks(&self) -> Result<std::collections::HashMap<String, String>, String> {
        let db = self.connect()?;
        let mut query = db.prepare("SELECT transport,id FROM task WHERE transport IS NOT NULL ORDER BY at DESC LIMIT 250").map_err(error)?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).map_err(error)?;
        rows.collect::<rusqlite::Result<_>>().map_err(error)
    }

    pub fn select_task(&self, task: &str) -> Result<(), String> {
        let db = self.connect()?;
        let room: String = db.query_row("SELECT room FROM task WHERE id=?1", [task], |row| row.get(0)).map_err(error)?;
        remember(&db, &room)
    }

    pub fn open_project(&self, root: &Path, room_name: &str) -> Result<String, String> {
        let root_text = root.to_str().ok_or("The folder path cannot be displayed.")?;
        let name = root.file_name().and_then(|name| name.to_str()).unwrap_or(root_text);
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let project: String = tx.query_row("INSERT INTO project(id,root,name) VALUES(?1,?2,?3)
            ON CONFLICT(root) DO UPDATE SET root=excluded.root RETURNING id", params![id(),root_text,name], |r| r.get(0)).map_err(error)?;
        let room: String = tx.query_row("SELECT id FROM room WHERE project=?1 ORDER BY rowid LIMIT 1", [&project], |r| r.get(0)).optional().map_err(error)?
            .map(Ok).unwrap_or_else(|| create_room(&tx, &project, room_name))?;
        remember(&tx, &room)?;
        tx.commit().map_err(error)?;
        self.touch_room(&room);
        Ok(room)
    }

    pub fn create_room(&self, project: &str, name: &str) -> Result<String, String> {
        let mut db = self.connect()?;
        let tx = db.transaction().map_err(error)?;
        let room = create_room(&tx, project, name)?;
        remember(&tx,&room)?;
        tx.commit().map_err(error)?;
        self.touch_room(&room);
        Ok(room)
    }

    pub fn root(&self, room: &str) -> Result<String, String> {
        self.connect()?.query_row("SELECT p.root FROM room r JOIN project p ON p.id=r.project WHERE r.id=?1",
            [room], |r| r.get(0)).map_err(error)
    }

    pub fn invite(&self, room: &str, session: &str, name: &str) -> Result<(), String> {
        self.connect()?.execute("INSERT INTO bot(id,room,session,name) VALUES(?1,?2,?3,?4) ON CONFLICT(room,session) DO UPDATE SET name=excluded.name,archived=0",
            params![id(),room,session,name]).map_err(error)?;
        self.touch_room(room);
        Ok(())
    }

    pub fn member_session(&self, room: &str, bot: &str) -> Result<String, String> {
        self.connect()?.query_row("SELECT session FROM bot WHERE room=?1 AND id=?2 AND archived=0", [room,bot], |row| row.get(0)).map_err(error)
    }

    pub fn post(&self, room: &str, text: &str) -> Result<(), String> {
        self.connect()?.execute("INSERT INTO message VALUES(?1,?2,?3,?4)",params![id(),room,text,time()]).map_err(error)?;
        self.touch_room(room);
        Ok(())
    }

    pub fn assign(&self, room: &str, bot: &str, prompt: &str, request: &str) -> Result<(), String> {
        let db = self.connect()?;
        db.execute("INSERT INTO task(id,room,bot,session,prompt,status,at)
            SELECT ?1,room,id,session,?4,'queued',?5 FROM bot WHERE id=?2 AND room=?3 AND archived=0
            ON CONFLICT(id) DO NOTHING", params![request,bot,room,prompt,time()]).map_err(error)?;
        let matches: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM task WHERE id=?1 AND room=?2 AND bot=?3 AND prompt=?4)",
            params![request,room,bot,prompt], |r| r.get(0)).map_err(error)?;
        if !matches { return Err("The selected member or request could not be used.".into()); }
        self.task_event(request);
        Ok(())
    }

    pub fn task_read_only(&self, task: &str) -> Result<bool, String> {
        self.connect()?.query_row("SELECT read_only FROM task WHERE id=?1", [task], |row| row.get(0)).map_err(error)
    }

    pub fn claim(&self) -> Result<Option<Dispatch>, String> {
        let db = self.connect()?;
        budget_gate::enforce(&db)?;
        let claimed = db.query_row("UPDATE task SET status='dispatching' WHERE id=(SELECT q.id FROM task q
            LEFT JOIN room_policy rp ON rp.room=q.room
            WHERE q.status='queued' AND COALESCE(rp.paused,0)=0
            AND NOT EXISTS(SELECT 1 FROM managed_chat c WHERE q.session='managed:' || c.id AND c.status IN ('running','approval','stopping'))
            AND NOT EXISTS(SELECT 1 FROM task active WHERE active.session=q.session
                AND active.status IN ('dispatching','sent','waiting','uncertain','needs_input'))
            AND (SELECT COUNT(*) FROM task active WHERE active.room=q.room
                AND active.status IN ('dispatching','sent','waiting','uncertain','needs_input')
                AND NOT EXISTS(SELECT 1 FROM delegation d JOIN task c ON c.id=d.child WHERE d.parent=active.id
                    AND c.status NOT IN ('completed','failed','cancelled','closed'))) < COALESCE(rp.parallel,2)
            ORDER BY q.at,q.rowid LIMIT 1)
            RETURNING id,session,(SELECT p.root FROM room r JOIN project p ON p.id=r.project WHERE r.id=task.room),prompt,
                EXISTS(SELECT 1 FROM room_policy rp WHERE rp.room=task.room AND rp.commander=task.bot),room,
                (SELECT p.system_prompt FROM bot b JOIN role_preset p ON p.id=b.role_id WHERE b.id=task.bot),
                (SELECT commander_prompt FROM room_policy rp WHERE rp.room=task.room),read_only",
            [], |r| Ok(Dispatch{id:r.get(0)?,session:r.get(1)?,root:r.get(2)?,prompt:r.get(3)?,commander:r.get(4)?,room:r.get(5)?,role_prompt:r.get(6)?,commander_prompt:r.get(7)?,read_only:r.get(8)?})).optional().map_err(error)?;
        if let Some(job) = &claimed {
            self.task_event(&job.id);
        }
        Ok(claimed)
    }

    pub fn pending_receipts(&self) -> Result<Vec<(String, String)>, String> {
        let db = self.connect()?;
        let mut statement = db.prepare("SELECT id,transport FROM task WHERE status='waiting' AND transport IS NOT NULL").map_err(error)?;
        let rows = statement.query_map([], |r| Ok((r.get(0)?,r.get(1)?))).map_err(error)?;
        rows.collect::<rusqlite::Result<_>>().map_err(error)
    }

    pub fn record_delivery(&self, task: &str, status: &str, transport: Option<&str>, detail: Option<&str>) -> Result<(), String> {
        self.connect()?.execute("UPDATE task SET transport=COALESCE(?3,transport),
            status=CASE WHEN status IN ('dispatching','waiting') THEN ?2 ELSE status END,
            detail=CASE WHEN status IN ('dispatching','waiting') THEN ?4 ELSE detail END
            WHERE id=?1 AND (status IN ('dispatching','waiting') OR (transport IS NULL AND ?3 IS NOT NULL))",
            params![task,status,transport,detail]).map_err(error)?;
        self.task_event(task);
        Ok(())
    }

    pub fn report(&self, task: &str, session: &str, status: &str, result: &str) -> Result<(), String> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        if status == "completed" && coordination::has_unfinished_children(&tx, task, session)? {
            return Err("Wait for the child tasks before reporting a completed result.".into());
        }
        let applied = tx.execute("UPDATE task SET status=?3,result=?4,detail=NULL WHERE id=?1 AND session=?2
            AND status IN ('dispatching','waiting','sent','uncertain','needs_input')",params![task,session,status,result]).map_err(error)?;
        if applied == 0 {
            let repeated: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM task WHERE id=?1 AND session=?2 AND status=?3 AND result=?4)",
                params![task,session,status,result], |r| r.get(0)).map_err(error)?;
            if !repeated { return Err("This session has no matching active task.".into()); }
        }
        if applied != 0 && status == "failed" { cancel_unsent_children(&tx,task)?; }
        tx.commit().map_err(error)?;
        self.task_event(task);
        Ok(())
    }

    pub fn close_task(&self, room: &str, task: &str) -> Result<(), String> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let count = tx.execute("UPDATE task SET status=CASE WHEN status IN ('queued','offline') THEN 'cancelled' ELSE 'closed' END
            WHERE id=?1 AND room=?2 AND status IN ('queued','offline','sent','waiting','uncertain','needs_input')",params![task,room]).map_err(error)?;
        if count == 0 { return Err("The task changed. Refresh and try again.".into()); }
        tx.execute("UPDATE media_job SET state='cancelled' WHERE state IN ('draft','queued') AND origin IN
            (SELECT id FROM task WHERE id=?1 AND session LIKE 'media:%')",[task]).map_err(error)?;
        cancel_unsent_children(&tx,task)?;
        tx.commit().map_err(error)?;
        self.task_event(task);
        self.touch_room(room);
        Ok(())
    }
}

fn cancel_unsent_children(db: &Connection, task: &str) -> Result<(), String> {
    db.execute("WITH RECURSIVE subtree(id) AS (SELECT child FROM delegation WHERE parent=?1
        UNION ALL SELECT d.child FROM delegation d JOIN subtree s ON d.parent=s.id)
        UPDATE task SET status='cancelled' WHERE status IN ('queued','offline') AND id IN (SELECT id FROM subtree)", [task]).map_err(error)?;
    Ok(())
}

fn remember(db: &Connection, room: &str) -> Result<(), String> {
    db.execute("INSERT INTO last_room VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET room=excluded.room", [room]).map_err(error)?;
    Ok(())
}

fn create_room(db: &Connection, project: &str, name: &str) -> Result<String, String> {
    let room = id();
    db.execute("INSERT INTO room VALUES(?1,?2,?3)",params![room,project,name]).map_err(error)?;
    Ok(room)
}

pub(super) fn values(db: &Connection, sql: &str, bindings: impl rusqlite::Params) -> Result<Vec<Value>, String> {
    let mut statement = db.prepare(sql).map_err(error)?;
    let rows = statement.query_map(bindings, |r| r.get::<_,String>(0)).map_err(error)?;
    rows.map(|row| serde_json::from_str(&row.map_err(error)?).map_err(|err| err.to_string())).collect()
}

pub(super) fn id() -> String { Uuid::new_v4().to_string() }
pub(super) fn time() -> i64 { chrono::Utc::now().timestamp_millis() }
pub(super) fn error(error: rusqlite::Error) -> String { format!("Workspace database: {error}") }

#[cfg(test)]
mod tests;
