//! Terminal sessions bound to a project checkout. Closing one releases the ConPTY.

use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use super::{git, store::Store};

struct Live {
    cwd: String,
    session: hud_platform_win::conpty::Session,
}

static SESSIONS: OnceLock<Mutex<HashMap<String, Live>>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<String, Live>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    Open { room: String, #[serde(default)] cwd: String },
    Write { id: String, data: String },
    Resize { id: String, cols: u16, rows: u16 },
    Read { id: String, #[serde(default)] cursor: u64 },
    Close { id: String },
}

pub(crate) fn command(store: &Store, action: Action) -> Result<Value, String> {
    match action {
        Action::Open { room, cwd } => {
            let root = store.root(&room)?;
            let folder = if cwd.is_empty() { root.clone() } else { cwd };
            if !git::contains(&folder, &root) {
                return Err("Open a terminal inside the project.".into());
            }
            let session = hud_platform_win::conpty::Session::open(Path::new(&folder), 100, 28)?;
            let id = uuid::Uuid::new_v4().to_string();
            sessions().lock().map_err(|error| error.to_string())?.insert(id.clone(), Live { cwd: folder.clone(), session });
            Ok(json!({ "id": id, "cwd": folder }))
        }
        Action::Write { id, data } => {
            let mut guard = sessions().lock().map_err(|error| error.to_string())?;
            let session = guard.get_mut(&id).ok_or("That terminal is closed.")?;
            session.session.write(data.as_bytes())?;
            Ok(json!(true))
        }
        Action::Resize { id, cols, rows } => {
            let guard = sessions().lock().map_err(|error| error.to_string())?;
            guard.get(&id).ok_or("That terminal is closed.")?.session.resize(cols, rows)?;
            Ok(json!(true))
        }
        Action::Read { id, cursor } => {
            let guard = sessions().lock().map_err(|error| error.to_string())?;
            let (output, cursor, reset) = guard.get(&id).ok_or("That terminal is closed.")?.session.read_from(cursor);
            Ok(json!({ "output": output, "cursor": cursor, "reset": reset }))
        }
        Action::Close { id } => {
            if let Some(mut live) = sessions().lock().map_err(|error| error.to_string())?.remove(&id) {
                live.session.close();
            }
            Ok(json!(true))
        }
    }
}

pub(super) fn close_under(dir: &str) {
    let Ok(mut guard) = sessions().lock() else { return };
    let ids: Vec<String> = guard
        .iter()
        .filter(|(_, live)| path_under(Path::new(&live.cwd), Path::new(dir)))
        .map(|(id, _)| id.clone())
        .collect();
    for id in ids {
        if let Some(mut live) = guard.remove(&id) {
            live.session.close();
        }
    }
}

fn path_under(cwd: &Path, dir: &Path) -> bool {
    let cwd_abs = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let dir_abs = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    cwd_abs == dir_abs || cwd_abs.starts_with(&dir_abs)
}

#[cfg(test)]
mod tests {
    use super::path_under;
    use std::path::Path;

    #[test]
    fn a_terminal_inside_the_worktree_is_closed_with_it() {
        let root = std::env::temp_dir().join(format!("hud-wt-{}", std::process::id()));
        let nested = root.join("sub");
        std::fs::create_dir_all(&nested).unwrap();
        assert!(path_under(&nested, &root));
        assert!(path_under(&root, &root));
        assert!(!path_under(&root, &nested));
        assert!(!path_under(Path::new(&root), Path::new(&root.join("missing-sibling"))));
        let _ = std::fs::remove_dir_all(&root);
    }
}
