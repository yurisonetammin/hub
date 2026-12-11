use super::{error, id, values, Store};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use std::path::PathBuf;

pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS media_job(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES room(id),
        kind TEXT NOT NULL, prompt TEXT NOT NULL, aspect TEXT NOT NULL, source TEXT REFERENCES media_job(id),
        origin TEXT REFERENCES task(id), state TEXT NOT NULL DEFAULT 'draft', remote TEXT, file TEXT, mime TEXT, detail TEXT, day TEXT);
    CREATE TABLE IF NOT EXISTS media_limit(singleton INTEGER PRIMARY KEY CHECK(singleton=1), images INTEGER NOT NULL, videos INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS media_usage(day TEXT NOT NULL, kind TEXT NOT NULL, count INTEGER NOT NULL, PRIMARY KEY(day,kind));
";

pub(crate) struct MediaJob {
    pub id: String,
    pub kind: String,
    pub prompt: String,
    pub aspect: String,
    pub source: Option<String>,
    pub remote: Option<String>,
    pub provider: String,
    pub model: Option<String>,
    pub params: crate::workspace::media::options::Parameters,
    pub source_path: Option<String>,
}

impl Store {
    pub fn media_add(
        &self,
        room: &str,
        kind: &str,
        prompt: &str,
        aspect: &str,
        source: Option<&str>,
        origin: Option<&str>,
    ) -> Result<String, String> {
        let db = self.connect()?;
        if let Some(source) = source {
            let valid: bool=db.query_row("SELECT EXISTS(SELECT 1 FROM media_job j JOIN room r ON r.id=j.room
                WHERE j.id=?1 AND j.kind='image' AND j.state='completed' AND r.project=(SELECT project FROM room WHERE id=?2))",
                [source,room],|r|r.get(0)).map_err(error)?;
            if !valid || kind != "video" {
                return Err("Select a completed image from this project.".into());
            }
        }
        let job = id();
        db.execute("INSERT INTO media_job(id,room,kind,prompt,aspect,source,origin) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![job,room,kind,prompt,aspect,source,origin]).map_err(error)?;
        self.media_event(&job);
        Ok(job)
    }

    pub fn media_limits(&self, limits: Option<(u32, u32)>) -> Result<Value, String> {
        let db = self.connect()?;
        if let Some((images, videos)) = limits {
            if images > 500 || videos > 100 {
                return Err("Choose between 0 and 500 images and 0 and 100 videos per day.".into());
            }
            db.execute("INSERT INTO media_limit VALUES(1,?1,?2) ON CONFLICT(singleton) DO UPDATE SET images=excluded.images,videos=excluded.videos",
                params![images,videos]).map_err(error)?;
        }
        let (images, videos) = db
            .query_row(
                "SELECT images,videos FROM media_limit WHERE singleton=1",
                [],
                |r| Ok((r.get::<_, u32>(0)?, r.get::<_, u32>(1)?)),
            )
            .optional()
            .map_err(error)?
            .unwrap_or((20, 4));
        Ok(json!({"images":images,"videos":videos}))
    }

    pub fn media_list(&self, room: &str) -> Result<Vec<Value>, String> {
        let mut jobs=values(&self.connect()?,"SELECT json_object('id',j.id,'kind',j.kind,'prompt',j.prompt,'aspect',j.aspect,'source',j.source,'origin',j.origin,
            'state',j.state,'mime',j.mime,'file',j.file,'detail',j.detail,'provider',j.provider,'model',j.model,'batch',j.batch_id,'exportedPath',j.exported_path) FROM media_job j JOIN room r ON r.id=j.room
            WHERE r.project=(SELECT project FROM room WHERE id=?1) ORDER BY j.rowid DESC LIMIT 100",[room])?;
        for job in &mut jobs {
            if job["state"] == "completed" {
                if let Some(file) = job["file"].as_str() {
                    job["artifactPath"] = json!(self.media_directory()?.join(file));
                }
            }
        }
        Ok(jobs)
    }

    pub fn media_specialists(
        &self,
        room: &str,
        image_name: &str,
        video_name: &str,
    ) -> Result<(), String> {
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        for (kind, name) in [("image", image_name), ("video", video_name)] {
            tx.execute(
                "INSERT INTO bot(id,room,session,name) VALUES(?1,?2,?3,?4) ON CONFLICT(room,session) DO NOTHING",
                params![id(), room, format!("media:{room}:{kind}"), name],
            )
            .map_err(error)?;
        }
        tx.commit().map_err(error)?;
        self.touch_room(room);
        Ok(())
    }

    pub fn media_specialist_draft(
        &self,
        task: &str,
        kind: &str,
        prompt: &str,
    ) -> Result<(), String> {
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let job = id();
        let changed=tx.execute("INSERT INTO media_job(id,room,kind,prompt,aspect,origin)
            SELECT ?2,room,?3,?4,'16:9',id FROM task WHERE id=?1 AND status='dispatching' AND session='media:' || room || ':' || ?3",
            params![task,job,kind,prompt]).map_err(error)?;
        if changed == 0 {
            return Err("The generation task is no longer active.".into());
        }
        tx.execute(
            "UPDATE task SET status='needs_input',result=?2 WHERE id=?1",
            params![task, hud_l10n::tr("workspace.media_task_draft")],
        )
        .map_err(error)?;
        tx.commit().map_err(error)?;
        self.media_event(&job);
        Ok(())
    }

    pub fn media_approve(&self, job: &str) -> Result<(), String> {
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let kind: String = tx
            .query_row(
                "SELECT kind FROM media_job WHERE id=?1 AND state='draft'",
                [job],
                |r| r.get(0),
            )
            .optional()
            .map_err(error)?
            .ok_or("This generation draft has already been handled.")?;
        let day = chrono::Local::now().format("%Y-%m-%d").to_string();
        let count: u32 = tx
            .query_row(
                "SELECT count FROM media_usage WHERE day=?1 AND kind=?2",
                [&day, &kind],
                |r| r.get(0),
            )
            .optional()
            .map_err(error)?
            .unwrap_or(0);
        let limit:u32=tx.query_row("SELECT CASE WHEN ?1='image' THEN images ELSE videos END FROM media_limit WHERE singleton=1",[&kind],|r|r.get(0))
            .optional().map_err(error)?.unwrap_or(if kind=="image"{20}else{4});
        let batch: Option<String> = tx.query_row("SELECT batch_id FROM media_job WHERE id=?1", [job], |row| row.get(0)).map_err(error)?;
        let ids = super::values(&tx, "SELECT json_quote(id) FROM media_job WHERE state='draft' AND (id=?1 OR batch_id=?2)",
            params![job,batch])?;
        let quantity = ids.len() as u32;
        if count.saturating_add(quantity) > limit {
            return Err("The daily generation count has been reached.".into());
        }
        tx.execute(
            "UPDATE media_job SET state='queued',day=?2 WHERE state='draft' AND (id=?1 OR batch_id=?3)",
            params![job,day,batch],
        )
        .map_err(error)?;
        update_specialist(&tx, job, "sent", None)?;
        tx.execute("INSERT INTO media_usage VALUES(?1,?2,?3) ON CONFLICT(day,kind) DO UPDATE SET count=count+excluded.count",
            params![day,kind,quantity]).map_err(error)?;
        tx.commit().map_err(error)?;
        for id in ids.iter().filter_map(Value::as_str) { self.media_event(id); }
        Ok(())
    }

    pub fn media_cancel(&self, job: &str) -> Result<(), String> {
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let changed=tx.execute("UPDATE media_job SET state='cancelled' WHERE id=?1 AND state IN ('draft','queued')",[job]).map_err(error)?;
        if changed == 0 {
            return Err("This request has already been submitted. Its provider status will continue to be tracked.".into());
        }
        update_specialist(&tx, job, "cancelled", None)?;
        tx.commit().map_err(error)?;
        self.media_event(job);
        Ok(())
    }

    pub fn media_claim(&self, gemini: bool, openai: bool) -> Result<Option<MediaJob>, String> {
        let job = self.connect()?.query_row("UPDATE media_job SET state='submitting' WHERE id=(SELECT id FROM media_job WHERE state='queued'
            AND ((provider='gemini' AND ?1) OR (provider='openai' AND ?2)) ORDER BY rowid LIMIT 1)
            RETURNING id,kind,prompt,aspect,source,remote,provider,model,params_json,source_path",params![gemini,openai],read_job).optional().map_err(error)?;
        if let Some(job) = &job {
            self.media_event(&job.id);
        }
        Ok(job)
    }

    pub fn media_pending(&self) -> Result<Vec<MediaJob>, String> {
        let db = self.connect()?;
        let mut st=db.prepare("SELECT id,kind,prompt,aspect,source,remote,provider,model,params_json,source_path FROM media_job WHERE state='remote' AND provider='gemini' ORDER BY rowid LIMIT 15").map_err(error)?;
        let rows = st.query_map([], read_job).map_err(error)?;
        rows.collect::<rusqlite::Result<_>>().map_err(error)
    }

    pub fn media_state(
        &self,
        id: &str,
        state: &str,
        remote: Option<&str>,
        file: Option<(&str, &str)>,
        detail: Option<&str>,
    ) -> Result<(), String> {
        let (name, mime) = file.map(|(a, b)| (Some(a), Some(b))).unwrap_or_default();
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let changed=tx.execute("UPDATE media_job SET state=?2,remote=COALESCE(?3,remote),file=COALESCE(?4,file),mime=COALESCE(?5,mime),detail=?6
            WHERE id=?1 AND state IN ('remote','submitting')",params![id,state,remote,name,mime,detail]).map_err(error)?;
        if changed > 0 && matches!(state, "completed" | "failed" | "uncertain") {
            let artifact = name
                .map(|name| {
                    self.media_directory()
                        .map(|dir| dir.join(name).to_string_lossy().into_owned())
                })
                .transpose()?;
            update_specialist(&tx, id, state, artifact.as_deref().or(detail))?;
        }
        tx.commit().map_err(error)?;
        self.media_event(id);
        Ok(())
    }

    pub fn media_asset(&self, id: &str) -> Result<(PathBuf, String), String> {
        let (file, mime): (String, String) = self
            .connect()?
            .query_row(
                "SELECT file,mime FROM media_job WHERE id=?1 AND state='completed'",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(error)?;
        let extension = match mime.as_str() {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            "video/mp4" => "mp4",
            _ => return Err("Unsupported media file format.".into()),
        };
        if file != format!("{id}.{extension}") {
            return Err("Invalid media file record.".into());
        }
        let root = self.media_directory()?.canonicalize().map_err(|error| error.to_string())?;
        let path = super::super::memory::checked_path(&root,&root.join(file))?;
        Ok((path,mime))
    }

    pub fn media_directory(&self) -> Result<PathBuf, String> {
        Ok(self
            .0
            .parent()
            .ok_or("The workbench data folder is unavailable.")?
            .join("workspace-media"))
    }
}

fn update_specialist(
    db: &rusqlite::Connection,
    job: &str,
    state: &str,
    result: Option<&str>,
) -> Result<(), String> {
    db.execute("UPDATE task SET status=?2,result=?3,detail=NULL WHERE id=(SELECT origin FROM media_job WHERE id=?1)
        AND session LIKE 'media:%' AND status IN ('needs_input','sent','uncertain')",params![job,state,result]).map_err(error)?;
    Ok(())
}

fn read_job(row: &rusqlite::Row<'_>) -> rusqlite::Result<MediaJob> {
    Ok(MediaJob {
        id: row.get(0)?,
        kind: row.get(1)?,
        prompt: row.get(2)?,
        aspect: row.get(3)?,
        source: row.get(4)?,
        remote: row.get(5)?,
        provider: row.get(6)?,
        model: row.get(7)?,
        params: row.get::<_, Option<String>>(8)?.and_then(|value| serde_json::from_str(&value).ok()).unwrap_or_default(),
        source_path: row.get(9)?,
    })
}
