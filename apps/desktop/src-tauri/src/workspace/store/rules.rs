use rusqlite::params;

use super::{error, id, time, Store};

impl Store {
    #[allow(dead_code)]
    pub(in super::super) fn allow_patterns(&self, project: &str, chat: &str) -> Result<Vec<String>, String> {
        let db = self.connect()?;
        let mut statement = db.prepare(
            "SELECT pattern FROM workspace_allow_rule WHERE action='allow' AND ((scope='project' AND project=?1) OR (scope='chat' AND chat=?2))",
        ).map_err(error)?;
        let rows = statement.query_map(params![project, chat], |row| row.get(0)).map_err(error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(error)
    }

    #[allow(dead_code)]
    pub(in super::super) fn save_allow_rule(&self, scope: &str, project: Option<&str>, chat: Option<&str>, pattern: &str) -> Result<(), String> {
        self.connect()?.execute(
            "INSERT INTO workspace_allow_rule(id,scope,project,chat,pattern,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
            params![id(), scope, project, chat, pattern, time()],
        ).map_err(error)?;
        Ok(())
    }
}
