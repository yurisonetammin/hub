//! Read-only project tree. Every path is resolved inside the checkout.

use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

use super::paths;
use super::store::Store;

const SKIP: &[&str] = &[".git", "node_modules", "target", "dist"];

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    Tree { room: String, #[serde(default)] path: String },
    Read { room: String, path: String },
    Search { room: String, query: String },
}

pub(crate) fn command(store: &Store, action: Action) -> Result<Value, String> {
    match action {
        Action::Tree { room, path } => {
            let root = checkout(store, &room)?;
            let directory = if path.is_empty() { root.clone() } else { paths::contained_file(&root, &path)? };
            Ok(json!({ "entries": list_dir(&directory, 0)? }))
        }
        Action::Read { room, path } => {
            let root = checkout(store, &room)?;
            let file = paths::contained_file(&root, &path)?;
            read_preview(&file)
        }
        Action::Search { room, query } => {
            let root = checkout(store, &room)?;
            let mut hits = Vec::new();
            search(&root, &query.to_ascii_lowercase(), &root, &mut hits);
            Ok(json!({ "hits": hits }))
        }
    }
}

fn checkout(store: &Store, room: &str) -> Result<std::path::PathBuf, String> {
    let root = store.root(room)?;
    Path::new(&root).canonicalize().map_err(|error| error.to_string())
}

fn list_dir(directory: &Path, depth: usize) -> Result<Vec<Value>, String> {
    if depth > 2 {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for item in fs::read_dir(directory).map_err(|error| error.to_string())?.flatten().take(200) {
        let name = item.file_name().to_string_lossy().into_owned();
        if SKIP.contains(&name.as_str()) {
            continue;
        }
        let is_dir = item.path().is_dir();
        entries.push(json!({ "name": name, "dir": is_dir }));
    }
    entries.sort_by(|left, right| left["name"].as_str().unwrap_or("").cmp(right["name"].as_str().unwrap_or("")));
    Ok(entries)
}

fn read_preview(path: &Path) -> Result<Value, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    if bytes.len() > 200_000 || bytes.contains(&0) {
        return Err("That file is too large or binary to preview.".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "That file is not UTF-8.".to_owned())?;
    Ok(json!({ "text": text, "truncated": false }))
}

fn search(directory: &Path, query: &str, root: &Path, hits: &mut Vec<Value>) {
    if hits.len() >= 40 || query.is_empty() {
        return;
    }
    let Ok(entries) = fs::read_dir(directory) else { return };
    for item in entries.flatten() {
        if hits.len() >= 40 {
            return;
        }
        let name = item.file_name().to_string_lossy().into_owned();
        if SKIP.contains(&name.as_str()) {
            continue;
        }
        let path = item.path();
        if path.is_dir() {
            search(&path, query, root, hits);
        } else if name.to_ascii_lowercase().contains(query) {
            if let Ok(relative) = path.strip_prefix(root) {
                hits.push(json!(relative.to_string_lossy()));
            }
        }
    }
}
