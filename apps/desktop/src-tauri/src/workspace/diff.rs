//! Unified diff parsing plus the workbench review actions that sit on top of git.

use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;

use super::store::Store;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub file: String,
    pub header: String,
    pub body: String,
}

pub fn parse_unified(text: &str) -> Vec<Hunk> {
    let mut hunks = Vec::new();
    let mut file = String::new();
    let mut header = String::new();
    let mut body = String::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("+++ b/") {
            if !header.is_empty() {
                hunks.push(Hunk { file: file.clone(), header: header.clone(), body: body.clone() });
                body.clear();
            }
            file = name.to_owned();
            header.clear();
        } else if line.starts_with("@@") {
            if !header.is_empty() {
                hunks.push(Hunk { file: file.clone(), header: header.clone(), body: body.clone() });
                body.clear();
            }
            header = line.to_owned();
        } else if !header.is_empty() {
            body.push_str(line);
            body.push('\n');
        }
    }
    if !header.is_empty() {
        hunks.push(Hunk { file, header, body });
    }
    hunks
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    WorktreeDiff { room: String, #[serde(default)] path: String },
    AddComment { room: String, worktree_path: String, file_path: String, line_num: i64, side: String, body: String },
    ResolveComment { id: String },
    Comments { room: String },
}

pub(crate) fn command(store: &Store, action: Action) -> Result<Value, String> {
    match action {
        Action::WorktreeDiff { room, path } => {
            let root = store.root(&room)?;
            let cwd = if path.is_empty() { root } else { path };
            if !super::git::contains(&cwd, &store.root(&room)?) {
                return Err("That worktree is outside the project.".into());
            }
            let text = git_diff(Path::new(&cwd))?;
            let truncated = text.len() > 200_000;
            let shown = if truncated { text.chars().take(200_000).collect::<String>() } else { text };
            let parts = parse_unified(&shown);
            Ok(json!({
                "diff": shown,
                "truncated": truncated,
                "hunks": parts.len(),
                "parts": parts.iter().map(|part| json!({"file": part.file, "header": part.header, "body": part.body})).collect::<Vec<_>>(),
            }))
        }
        Action::AddComment { room, worktree_path, file_path, line_num, side, body } => {
            store.add_diff_comment(&room, &worktree_path, &file_path, line_num, &side, &body)?;
            Ok(json!(true))
        }
        Action::ResolveComment { id } => {
            store.resolve_diff_comment(&id)?;
            Ok(json!(true))
        }
        Action::Comments { room } => Ok(json!(store.diff_comments(&room)?)),
    }
}

fn git_diff(cwd: &Path) -> Result<String, String> {
    super::git::git(cwd, &["diff", "--stat", "--patch", "--", ".", ":(exclude)*.lock"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_two_hunks() {
        let text = "+++ b/src/a.rs\n@@ -1 +1 @@\n-old\n+new\n@@ -8 +8 @@\n-left\n+right\n";
        let hunks = parse_unified(text);
        assert_eq!(hunks.len(), 2);
        assert_eq!(hunks[0].file, "src/a.rs");
        assert!(hunks[1].body.contains("+right"));
    }
}
