use super::{error, remember, Store};
use rusqlite::{OptionalExtension, TransactionBehavior};

impl Store {
    pub fn delete_project(&self, project: &str) -> Result<(), String> {
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let busy: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM task t JOIN room r ON r.id=t.room
            LEFT JOIN delegation d ON d.child=t.id WHERE r.project=?1 AND (t.status='dispatching' OR d.notice='sending'))",
            [project], |row| row.get(0)).map_err(error)?;
        let active_chat: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM managed_chat c JOIN room r ON r.id=c.room
            WHERE r.project=?1 AND c.status IN ('running','approval','stopping'))",
                [project],
                |row| row.get(0),
            )
            .map_err(error)?;
        let active_media: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM media_job j JOIN room r ON r.id=j.room
            WHERE r.project=?1 AND j.state IN ('submitting','remote'))",
                [project],
                |row| row.get(0),
            )
            .map_err(error)?;
        if busy || active_chat || active_media {
            return Err("Wait for active deliveries, conversations or media jobs before deleting the project.".into());
        }
        let selection_removed = tx
            .execute(
                "DELETE FROM last_room WHERE room IN (SELECT id FROM room WHERE project=?1)",
                [project],
            )
            .map_err(error)?
            != 0;
        for statement in [
            "DELETE FROM trigger_run WHERE rule_id IN (SELECT id FROM trigger_rule WHERE room IN (SELECT id FROM room WHERE project=?1))",
            "DELETE FROM trigger_rule WHERE room IN (SELECT id FROM room WHERE project=?1)",
            "DELETE FROM fanout_item WHERE task_id IN (SELECT t.id FROM task t JOIN room r ON r.id=t.room WHERE r.project=?1) OR group_id IN (SELECT id FROM fanout_group WHERE room IN (SELECT id FROM room WHERE project=?1))",
            "DELETE FROM fanout_group WHERE room IN (SELECT id FROM room WHERE project=?1)",
            "DELETE FROM room_note WHERE room IN (SELECT id FROM room WHERE project=?1)",
            "DELETE FROM chat_queue WHERE chat IN (SELECT c.id FROM managed_chat c JOIN room r ON r.id=c.room WHERE r.project=?1)",
            "DELETE FROM chat_checkpoint WHERE chat IN (SELECT c.id FROM managed_chat c JOIN room r ON r.id=c.room WHERE r.project=?1)",
            "DELETE FROM diff_comment WHERE room IN (SELECT id FROM room WHERE project=?1)",
            "DELETE FROM worktree_meta WHERE room IN (SELECT id FROM room WHERE project=?1)",
            "DELETE FROM workflow_run WHERE room IN (SELECT id FROM room WHERE project=?1)",
            "DELETE FROM workspace_allow_rule WHERE project=?1 OR chat IN (SELECT c.id FROM managed_chat c JOIN room r ON r.id=c.room WHERE r.project=?1)",
            "DELETE FROM memory_proposal WHERE project=?1",
            "DELETE FROM project_skill_pref WHERE project=?1",
            "DELETE FROM project_memory_pref WHERE project=?1",
            "DELETE FROM trusted_setup WHERE root=(SELECT root FROM project WHERE id=?1)",
            "DELETE FROM acknowledged_failure WHERE task IN (SELECT t.id FROM task t JOIN room r ON r.id=t.room WHERE r.project=?1)",
            "DELETE FROM delegation WHERE child IN (SELECT t.id FROM task t JOIN room r ON r.id=t.room WHERE r.project=?1)",
            "DELETE FROM room_policy WHERE room IN (SELECT id FROM room WHERE project=?1)",
            "DELETE FROM media_job WHERE room IN (SELECT id FROM room WHERE project=?1)",
            "DELETE FROM task WHERE room IN (SELECT id FROM room WHERE project=?1)",
            "DELETE FROM chat_message WHERE chat IN (SELECT c.id FROM managed_chat c JOIN room r ON r.id=c.room WHERE r.project=?1)",
            "DELETE FROM managed_chat WHERE room IN (SELECT id FROM room WHERE project=?1)",
            "DELETE FROM message WHERE room IN (SELECT id FROM room WHERE project=?1)",
            "DELETE FROM bot WHERE room IN (SELECT id FROM room WHERE project=?1)",
            "DELETE FROM room WHERE project=?1",
            "DELETE FROM project WHERE id=?1",
        ] {
            tx.execute(statement,[project]).map_err(error)?;
        }
        if selection_removed {
            let next: Option<String> = tx
                .query_row(
                    "SELECT id FROM room ORDER BY rowid DESC LIMIT 1",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .map_err(error)?;
            if let Some(room) = next {
                remember(&tx, &room)?;
            }
        }
        tx.commit().map_err(error)
    }
}
