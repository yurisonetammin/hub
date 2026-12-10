use rusqlite::params;
use serde_json::Value;

use super::{error, id, time, values, Store};

impl Store {
    pub fn add_diff_comment(&self, room: &str, worktree: &str, file: &str, line: i64, side: &str, body: &str) -> Result<(), String> {
        self.connect()?.execute(
            "INSERT INTO diff_comment(id,room,worktree_path,file_path,line_num,side,body,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![id(), room, worktree, file, line, side, body, time()],
        ).map_err(error)?;
        Ok(())
    }

    pub fn resolve_diff_comment(&self, comment: &str) -> Result<(), String> {
        self.connect()?.execute("UPDATE diff_comment SET resolved=1 WHERE id=?1", [comment]).map_err(error)?;
        Ok(())
    }

    pub fn diff_comments(&self, room: &str) -> Result<Vec<Value>, String> {
        values(&self.connect()?, "SELECT json_object('id',id,'file',file_path,'line',line_num,'side',side,'body',body,'resolved',resolved)
            FROM diff_comment WHERE room=?1 ORDER BY created_at", [room])
    }

    pub fn upsert_note(&self, room: &str, key: &str, title: &str, content: &str, author: &str, expected: Option<i64>) -> Result<(), String> {
        let db = self.connect()?;
        if let Some(expected) = expected {
            let changed = db.execute("UPDATE room_note SET title=?3, content=?4, author=?5, updated_at=?6 WHERE room=?1 AND key=?2 AND updated_at=?7",
                params![room, key, title, content, author, time(), expected]).map_err(error)?;
            if changed == 0 {
                return Err("The blackboard note changed. Reload it and try again.".into());
            }
            return Ok(());
        }
        db.execute("INSERT INTO room_note(id,room,key,title,content,author,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7)
            ON CONFLICT(room,key) DO UPDATE SET title=excluded.title, content=excluded.content, author=excluded.author, updated_at=excluded.updated_at",
            params![id(), room, key, title, content, author, time()]).map_err(error)?;
        Ok(())
    }

    pub fn notes(&self, room: &str) -> Result<Vec<Value>, String> {
        values(&self.connect()?, "SELECT json_object('id',id,'key',key,'title',title,'content',content,'author',author,'updatedAt',updated_at)
            FROM room_note WHERE room=?1 ORDER BY updated_at DESC", [room])
    }

    pub fn project_of_room(&self, room: &str) -> Result<String, String> {
        self.connect()?.query_row("SELECT project FROM room WHERE id=?1", [room], |row| row.get(0)).map_err(error)
    }

    pub fn project_root(&self, project: &str) -> Result<String, String> {
        self.connect()?.query_row("SELECT root FROM project WHERE id=?1", [project], |row| row.get(0)).map_err(error)
    }

    pub fn role_presets(&self) -> Result<Vec<Value>, String> {
        values(&self.connect()?, "SELECT json_object('id',id,'name',name,'engine',engine_hint,'prompt',system_prompt,'sandbox',sandbox_mode)
            FROM role_preset ORDER BY name", [])
    }

    pub fn open_fanout(&self, room: &str, prompt: &str) -> Result<String, String> {
        let group = id();
        self.connect()?.execute("INSERT INTO fanout_group(id,room,prompt,created_at) VALUES(?1,?2,?3,?4)",
            params![group, room, prompt, time()]).map_err(error)?;
        Ok(group)
    }

    pub fn link_fanout(&self, group: &str, task: &str, worktree: Option<&str>) -> Result<(), String> {
        self.connect()?.execute("INSERT INTO fanout_item(group_id,task_id,worktree_path) VALUES(?1,?2,?3)",
            params![group, task, worktree]).map_err(error)?;
        Ok(())
    }

    pub fn propose_memory(&self, project: &str, file: &str, title: &str, content: &str, author: Option<&str>) -> Result<String, String> {
        let proposal = id();
        self.connect()?.execute(
            "INSERT INTO memory_proposal(id,project,target_file,title,diff_or_content,author_bot,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![proposal, project, file, title, content, author, time()],
        ).map_err(error)?;
        Ok(proposal)
    }

    pub fn memory_proposals(&self, project: &str) -> Result<Vec<Value>, String> {
        values(&self.connect()?, "SELECT json_object('id',id,'file',target_file,'title',title,'content',diff_or_content,'status',status)
            FROM memory_proposal WHERE project=?1 AND status='pending' ORDER BY created_at", [project])
    }

    pub fn trust_setup(&self, root: &str, digest: &str, accept: bool) -> Result<bool, String> {
        let db = self.connect()?;
        if !accept {
            return db.query_row("SELECT EXISTS(SELECT 1 FROM trusted_setup WHERE root=?1 AND digest=?2)", [root, digest], |row| row.get(0)).map_err(error);
        }
        db.execute("INSERT INTO trusted_setup(root,digest,trusted_at) VALUES(?1,?2,?3) ON CONFLICT(root) DO UPDATE SET digest=excluded.digest, trusted_at=excluded.trusted_at",
            params![root, digest, time()]).map_err(error)?;
        Ok(true)
    }

    pub fn decide_memory(&self, proposal: &str, accept: bool) -> Result<(String, String, String), String> {
        let db = self.connect()?;
        let (project, file, content): (String, String, String) = db.query_row(
            "SELECT project,target_file,diff_or_content FROM memory_proposal WHERE id=?1 AND status='pending'",
            [proposal], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).map_err(error)?;
        db.execute("UPDATE memory_proposal SET status=?2 WHERE id=?1", params![proposal, if accept { "accepted" } else { "rejected" }]).map_err(error)?;
        Ok((project, file, content))
    }
}
