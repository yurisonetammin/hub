//! Events are published only after the SQLite statement has committed.

use super::Store;
use crate::workspace::events::WorkspaceEvent;
use serde_json::Value;

impl Store {
    pub(crate) fn event_seq(&self) -> u64 {
        self.1.get().map(|hooks| hooks.bus.current()).unwrap_or(0)
    }

    pub(in super::super) fn touch_room(&self, room: &str) {
        self.emit(WorkspaceEvent::RoomChanged { seq: 0, room: room.to_owned() });
    }

    pub(super) fn chat_delta(&self, chat: &str, key: &str, delta: &str, role: &str, kind: &str) {
        self.emit(WorkspaceEvent::ChatDelta {
            seq: 0,
            chat: chat.to_owned(),
            key: key.to_owned(),
            delta: delta.to_owned(),
            role: Some(role.to_owned()),
            kind: Some(kind.to_owned()),
        });
    }

    pub(super) fn chat_item(&self, chat: &str, item: Value) {
        self.emit(WorkspaceEvent::ChatItem { seq: 0, chat: chat.to_owned(), item });
    }

    pub(super) fn chat_phase(&self, chat: &str, status: &str, detail: Option<&str>, approval: Option<&Value>) {
        self.emit(WorkspaceEvent::ChatState {
            seq: 0,
            chat: chat.to_owned(),
            status: status.to_owned(),
            detail: detail.map(str::to_owned),
            approval: approval.cloned(),
        });
        if matches!(status, "approval" | "failed" | "interrupted" | "stopping" | "needs_input") {
            self.emit(WorkspaceEvent::AttentionChanged { seq: 0 });
        }
    }

    pub(super) fn task_event(&self, task: &str) {
        let Ok(db) = self.connect() else { return };
        let Ok((room, status, detail, result)) = db.query_row(
            "SELECT room, status, detail, result FROM task WHERE id=?1",
            [task],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        ) else {
            return;
        };
        self.emit(WorkspaceEvent::TaskUpdated {
            seq: 0,
            room,
            task: task.to_owned(),
            status: Some(status.clone()),
            detail,
            result,
        });
        if matches!(status.as_str(), "needs_input" | "failed" | "uncertain" | "completed" | "cancelled" | "closed") {
            self.emit(WorkspaceEvent::AttentionChanged { seq: 0 });
        }
    }

    pub(super) fn media_event(&self, job: &str) {
        let Ok(db) = self.connect() else { return };
        let Ok((room, state, detail, origin)) = db.query_row(
            "SELECT room, state, detail, origin FROM media_job WHERE id=?1",
            [job],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        ) else {
            return;
        };
        self.emit(WorkspaceEvent::MediaUpdated {
            seq: 0,
            room,
            job: job.to_owned(),
            state: Some(state.clone()),
            detail,
        });
        if let Some(task) = origin {
            self.task_event(&task);
        }
        if matches!(state.as_str(), "completed" | "failed" | "uncertain" | "cancelled" | "draft") {
            self.emit(WorkspaceEvent::AttentionChanged { seq: 0 });
        }
    }
}
