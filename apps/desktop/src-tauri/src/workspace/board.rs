//! Shared notes, role presets, and competitive fan-out.

use serde::Deserialize;
use serde_json::{json, Value};
mod fanout;

use super::{bounded, store::Store};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    Notes { room: String },
    SaveNote { room: String, key: String, title: String, content: String },
    Roles,
    UpdateMember { room: String, bot: String, name: String, role: Option<String> },
    ArchiveMember { room: String, bot: String },
    CommanderPrompt { room: String, prompt: String },
    Compare { room: String },
    Adopt { room: String, group: String, task: String },
    Cleanup { room: String, group: String },
    Fanout { room: String, prompt: String, members: Vec<String> },
}

pub(crate) fn command(store: &Store, service: &super::managed::Service, action: Action) -> Result<Value, String> {
    match action {
        Action::Notes { room } => Ok(json!(store.notes(&room)?)),
        Action::SaveNote { room, key, title, content } => {
            store.upsert_note(&room, bounded(&key, 64)?, bounded(&title, 120)?, bounded(&content, 8000)?, "person", None)?;
            store.poke();
            Ok(json!(store.notes(&room)?))
        }
        Action::UpdateMember { room, bot, name, role } => {
            store.update_member(&room, &bot, bounded(&name, 64)?, role.as_deref())?;
            Ok(json!(true))
        }
        Action::ArchiveMember { room, bot } => {
            store.archive_member(&room, &bot)?;
            Ok(json!(true))
        }
        Action::CommanderPrompt { room, prompt } => {
            store.commander_prompt(&room, super::memory::truncate_utf8(prompt.trim(), 8000))?;
            Ok(json!(true))
        }
        Action::Roles => Ok(json!(store.role_presets()?)),
        Action::Fanout { room, prompt, members } => fanout::start(store, &room, bounded(&prompt, 8000)?, &members),
        Action::Compare { room } => fanout::compare(store, &room),
        Action::Adopt { room, group, task } => fanout::adopt(store, &room, &group, &task),
        Action::Cleanup { room, group } => fanout::cleanup(store, service, &room, &group),
    }
}
