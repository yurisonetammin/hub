//! Shared notes, role presets, and competitive fan-out.

use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;

use super::{bounded, git, store::Store};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    Notes { room: String },
    SaveNote { room: String, key: String, title: String, content: String },
    Roles,
    Fanout { room: String, prompt: String, members: Vec<String> },
}

pub(crate) fn command(store: &Store, action: Action) -> Result<Value, String> {
    match action {
        Action::Notes { room } => Ok(json!(store.notes(&room)?)),
        Action::SaveNote { room, key, title, content } => {
            store.upsert_note(&room, bounded(&key, 64)?, bounded(&title, 120)?, bounded(&content, 8000)?, "person", None)?;
            store.poke();
            Ok(json!(store.notes(&room)?))
        }
        Action::Roles => Ok(json!(store.role_presets()?)),
        Action::Fanout { room, prompt, members } => fanout(store, &room, bounded(&prompt, 8000)?, &members),
    }
}

fn fanout(store: &Store, room: &str, prompt: &str, members: &[String]) -> Result<Value, String> {
    if members.is_empty() || members.len() > 8 {
        return Err("Choose between 1 and 8 members.".into());
    }
    let group = store.open_fanout(room, prompt)?;
    let mut items = Vec::new();
    for member in members {
        let request = uuid::Uuid::new_v4().to_string();
        let worktree = try_worktree(store, room);
        let text = match &worktree {
            Some(path) => format!("{prompt}\n\nWork only in this worktree:\n{path}"),
            None => prompt.to_owned(),
        };
        store.assign(room, member, &text, &request)?;
        store.link_fanout(&group, &request, worktree.as_deref())?;
        items.push(json!({ "task": request, "member": member, "worktree": worktree }));
    }
    store.poke();
    Ok(json!({ "group": group, "items": items }))
}

fn try_worktree(store: &Store, room: &str) -> Option<String> {
    let root = store.root(room).ok()?;
    let root = Path::new(&root);
    let name = format!("hud/fan-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let directory = store.0.parent()?.join("worktrees").join(name.replace('/', "-"));
    let parent = directory.parent()?.to_path_buf();
    hud_platform_win::acl::private_directory(&parent).ok()?;
    let path = directory.to_str()?.to_owned();
    git::git(root, &["-c", "core.hooksPath=NUL", "worktree", "add", "-b", &name, &path, "HEAD"]).ok()?;
    Some(path)
}
