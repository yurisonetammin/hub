use super::{error, Store};
use crate::hud_attention::TurnInfo;

fn excerpt(text: &str, limit: usize) -> String {
    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = compact.chars();
    let mut out: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() { out.push('…'); }
    out
}

impl Store {
    // Match the exact user turn, even when the resident serves multiple queued requests.
    pub(crate) fn attention_info(&self, chat: &str, turn: &str, detail: Option<&str>) -> TurnInfo {
        let info = self.connect().and_then(|db| db.query_row(
            "SELECT c.engine,p.name,c.cwd,c.name,
               (SELECT substr(text,1,300) FROM chat_message WHERE chat=c.id AND role='user' AND key=?2),
               (SELECT substr(text,1,900) FROM chat_message WHERE chat=c.id AND role='assistant'
                 AND substr(key,1,length(?2)+1)=?2 || ':' AND trim(text)<>'' ORDER BY seq DESC LIMIT 1)
             FROM managed_chat c JOIN room r ON r.id=c.room JOIN project p ON p.id=r.project WHERE c.id=?1",
            [chat,turn], |row| {
                let engine: String = row.get(0)?;
                let name: String = row.get(3)?;
                let prompt: Option<String> = row.get(4)?;
                let answer: Option<String> = row.get(5)?;
                let title = prompt.as_deref().and_then(|s| s.lines().find(|l| !l.trim().is_empty()))
                    .filter(|s| !s.trim_start().starts_with("data:")).unwrap_or(&name);
                Ok(TurnInfo {
                    agent: engine.replace('-', "_"), project: row.get(1)?, cwd: row.get(2)?,
                    title: excerpt(title, 84),
                    summary: excerpt(detail.or(answer.as_deref()).unwrap_or_default(), 260),
                })
            }).map_err(error));
        info.unwrap_or_else(|err| {
            tracing::warn!(%err, "Could not read HUD turn details");
            TurnInfo { summary: excerpt(detail.unwrap_or_default(), 260), ..TurnInfo::default() }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_is_scoped_to_the_actual_agent_and_turn() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let store = Store::initialize(dir.path().join("fixture.db")).unwrap();
        store.connect().unwrap().execute_batch("
            INSERT INTO project(id,root,name) VALUES('p','E:/shop','shop');
            INSERT INTO room(id,project,name) VALUES('r','p','dev');
            INSERT INTO managed_chat(id,room,name,cwd,engine) VALUES('c','r','Review','E:/shop','claude-code');
            INSERT INTO chat_message(chat,key,role,text) VALUES
              ('c','a','user','Review checkout'),('c','a:1','assistant','Tests passed'),
              ('c','ab:1','assistant','Other reply');").unwrap();
        let info = store.attention_info("c", "a", None);
        assert_eq!(info.agent, "claude_code");
        assert_eq!(info.project, "shop");
        assert_eq!(info.title, "Review checkout");
        assert_eq!(info.summary, "Tests passed");
        assert_eq!(store.attention_info("c", "a", Some("Timeout")).summary, "Timeout");
    }
}
