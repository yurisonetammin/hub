use serde_json::{json, Value};

use super::{values, Store};

impl Store {
    pub fn sidebar_projects(&self) -> Result<Value, String> {
        let db = self.connect()?;
        let projects = values(
            &db,
            "SELECT json_object('id',p.id,'name',p.name,'root',p.root,'rooms',
                COALESCE((SELECT json_group_array(json_object('id',r.id,'name',r.name))
                    FROM room r WHERE r.project=p.id ORDER BY r.rowid), json('[]')))
             FROM project p ORDER BY p.name COLLATE NOCASE",
            [],
        )?;
        let mut out = Vec::with_capacity(projects.len());
        for mut project in projects {
            let pid = project["id"].as_str().unwrap_or_default().to_owned();
            let chats = values(
                &db,
                "SELECT json_object('id',c.id,'room',c.room,'name',c.name,'engine',c.engine,
                    'status',c.status,'cwd',c.cwd,'handoffFrom',c.handoff_from,
                    'pending',CASE WHEN c.status='approval' THEN json('true') ELSE json('false') END)
                 FROM managed_chat c
                 JOIN room r ON r.id=c.room
                 WHERE r.project=?1
                   AND NOT EXISTS(SELECT 1 FROM bot b WHERE b.session='managed:' || c.id AND b.archived=1)
                 ORDER BY c.status='approval' DESC, c.rowid DESC",
                [&pid],
            )?;
            let mut enriched = Vec::with_capacity(chats.len());
            let mut pending_count = 0_usize;
            for mut chat in chats {
                if chat["pending"].as_bool() == Some(true) || chat["pending"].as_i64() == Some(1) {
                    pending_count += 1;
                }
                let cid = chat["id"].as_str().unwrap_or_default().to_owned();
                let children = values(
                    &db,
                    "SELECT json_object('id',c.id,'name',cb.name,'status',c.status,
                        'engine',mc.engine,'chatId',mc.id,'text',c.prompt)
                     FROM task p
                     JOIN delegation d ON d.parent=p.id
                     JOIN task c ON c.id=d.child
                     JOIN bot cb ON cb.id=c.bot
                     LEFT JOIN managed_chat mc ON c.session='managed:' || mc.id
                     WHERE p.session='managed:' || ?1
                     ORDER BY c.at DESC LIMIT 8",
                    [&cid],
                )?;
                chat["children"] = json!(children);
                enriched.push(chat);
            }
            project["chats"] = json!(enriched);
            project["pendingCount"] = json!(pending_count);
            out.push(project);
        }
        let hostname = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "Agent HUD".to_owned());
        Ok(json!({ "hostname": hostname, "projects": out }))
    }
}
