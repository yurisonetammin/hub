use super::{error, Store};
use rusqlite::{params, TransactionBehavior};

impl Store {
    pub fn update_member(&self, room: &str, bot: &str, name: &str, role: Option<&str>) -> Result<(), String> {
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let count = tx
            .execute(
                "UPDATE bot SET name=?3,role_id=?4 WHERE room=?1 AND id=?2 AND archived=0
            AND (?4 IS NULL OR EXISTS(SELECT 1 FROM role_preset WHERE id=?4))",
                params![room, bot, name, role],
            )
            .map_err(error)?;
        if count == 0 {
            return Err("The member or role is unavailable.".into());
        }
        tx.execute("UPDATE managed_chat SET name=?3 WHERE room=?1 AND 'managed:' || id=(SELECT session FROM bot WHERE id=?2)",
            params![room,bot,name]).map_err(error)?;
        tx.commit().map_err(error)?;
        self.touch_room(room);
        Ok(())
    }

    pub fn archive_member(&self, room: &str, bot: &str) -> Result<(), String> {
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let busy: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM task WHERE room=?1 AND bot=?2
            AND status NOT IN ('completed','failed','cancelled','closed')) OR EXISTS(SELECT 1 FROM managed_chat c JOIN bot b
            ON b.session='managed:' || c.id WHERE b.room=?1 AND b.id=?2 AND c.status IN ('running','approval','stopping'))",
            [room,bot], |row| row.get(0)).map_err(error)?;
        if busy {
            return Err("Finish or close this member's active work before archiving.".into());
        }
        let count = tx
            .execute(
                "UPDATE bot SET archived=1 WHERE room=?1 AND id=?2 AND archived=0",
                [room, bot],
            )
            .map_err(error)?;
        if count == 0 {
            return Err("The member is unavailable.".into());
        }
        tx.execute(
            "UPDATE room_policy SET commander=NULL WHERE room=?1 AND commander=?2",
            [room, bot],
        )
        .map_err(error)?;
        tx.commit().map_err(error)?;
        self.touch_room(room);
        Ok(())
    }

    pub fn commander_prompt(&self, room: &str, prompt: &str) -> Result<(), String> {
        self.connect()?
            .execute(
                "INSERT INTO room_policy(room,commander_prompt) VALUES(?1,NULLIF(?2,''))
            ON CONFLICT(room) DO UPDATE SET commander_prompt=excluded.commander_prompt",
                [room, prompt],
            )
            .map_err(error)?;
        self.touch_room(room);
        Ok(())
    }
}
