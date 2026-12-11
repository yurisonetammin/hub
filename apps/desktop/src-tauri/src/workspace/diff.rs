//! Unified diff parsing plus the workbench review actions that sit on top of git.

use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;

use super::store::Store;
use super::managed::Service;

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
    Commit { room: String, message: String, #[serde(default)] path: String },
    Push { room: String, #[serde(default)] path: String },
    CreatePr { room: String, title: String, #[serde(default)] body: String, #[serde(default)] path: String },
    SendCommentsToChat { room: String, chat: String },
}

pub(crate) fn command(store: &Store, service: &Service, action: Action) -> Result<Value, String> {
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
        Action::Commit { room, message, path } => {
            let cwd = cwd(store, &room, &path)?;
            let message = super::bounded(&message, 2000)?;
            super::git::git(&cwd, &["add", "-A"])?;
            super::git::git(&cwd, &commit_git_args(message))?;
            Ok(json!({ "committed": true }))
        }
        Action::Push { room, path } => {
            let cwd = cwd(store, &room, &path)?;
            super::git::git(&cwd, &["push", "-u", "origin", "HEAD"])?;
            Ok(json!({ "pushed": true }))
        }
        Action::CreatePr { room, title, body, path } => {
            let cwd = cwd(store, &room, &path)?;
            let title = super::bounded(&title, 200)?;
            let body = if body.trim().is_empty() { title.to_owned() } else { super::bounded(&body, 8000)?.to_owned() };
            let mut command = std::process::Command::new("gh");
            hud_platform_win::process::configure_no_window(&mut command);
            let output = command.args(["pr", "create", "--title", title, "--body", &body]).current_dir(&cwd).output().map_err(|error| format!("GitHub CLI (gh) was not found: {error}"))?;
            if !output.status.success() {
                return Err(String::from_utf8_lossy(&output.stderr).chars().take(600).collect());
            }
            Ok(json!({ "url": String::from_utf8_lossy(&output.stdout).trim() }))
        }
        Action::SendCommentsToChat { room, chat } => {
            let entry = store.chat(&chat)?;
            if entry.room != room { return Err("That conversation is in another room.".into()); }
            let prompt = super::store::rich::review_lines(&store.diff_comments(&room)?);
            if !prompt.lines().any(|line| line.starts_with("- ")) { return Err("There are no open review comments.".into()); }
            service.deliver(store, &chat, &prompt)?;
            Ok(json!({ "sent": true }))
        }
    }
}

fn cwd(store: &Store, room: &str, path: &str) -> Result<std::path::PathBuf, String> {
    let root = store.root(room)?;
    let cwd = if path.is_empty() { root.clone() } else { path.to_owned() };
    if !super::git::contains(&cwd, &root) { return Err("That worktree is outside the project.".into()); }
    Ok(std::path::PathBuf::from(cwd))
}

pub fn worktree_patch(cwd: &Path) -> Result<String, String> {
    let mut text = super::git::git(cwd, &["diff", "HEAD", "--stat", "--patch", "--", ".", ":(exclude)*.lock"])?;
    let untracked = super::git::git(cwd, &["ls-files", "--others", "--exclude-standard"])?;
    for file in untracked.lines().map(str::trim).filter(|line| !line.is_empty() && !line.ends_with(".lock")) {
        let body = std::fs::read(cwd.join(file)).unwrap_or_default();
        if body.contains(&0) {
            text.push_str(&format!("\ndiff --git a/{file} b/{file}\nBinary file {file}\n"));
            continue;
        }
        if body.len() > 8000 {
            text.push_str(&format!("\ndiff --git a/{file} b/{file}\n--- /dev/null\n+++ b/{file}\n@@ truncated @@\n"));
            continue;
        }
        let body = String::from_utf8_lossy(&body);
        text.push_str(&format!("\ndiff --git a/{file} b/{file}\n--- /dev/null\n+++ b/{file}\n@@ -0,0 +1 @@\n"));
        for line in body.lines().take(200) {
            text.push('+');
            text.push_str(line);
            text.push('\n');
        }
    }
    Ok(text)
}

fn commit_git_args(message: &str) -> Vec<&str> {
    vec!["commit", "-m", message]
}

fn git_diff(cwd: &Path) -> Result<String, String> {
    worktree_patch(cwd)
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

    #[test]
    fn patch_includes_staged_and_untracked_files() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| {
            let status = std::process::Command::new("git").current_dir(root).args(args)
                .env("GIT_AUTHOR_NAME", "Agent HUD").env("GIT_AUTHOR_EMAIL", "hud@example.com")
                .env("GIT_COMMITTER_NAME", "Agent HUD").env("GIT_COMMITTER_EMAIL", "hud@example.com")
                .status().unwrap();
            assert!(status.success(), "{args:?}");
        };
        run(&["init"]);
        std::fs::write(root.join("a.txt"), "alpha\n").unwrap();
        run(&["add", "a.txt"]);
        run(&["commit", "-m", "init"]);
        std::fs::write(root.join("a.txt"), "beta\n").unwrap();
        run(&["add", "a.txt"]);
        std::fs::write(root.join("new.txt"), "fresh\n").unwrap();
        let patch = worktree_patch(root).unwrap();
        assert!(patch.contains("a.txt"), "{patch}");
        assert!(patch.contains("+fresh") || patch.contains("new.txt"), "{patch}");
        std::fs::write(root.join("big.txt"), "x".repeat(9000)).unwrap();
        let patch = worktree_patch(root).unwrap();
        assert!(patch.contains("big.txt"), "{patch}");
        assert!(patch.contains("truncated"), "{patch}");
    }

    #[test]
    fn commit_keeps_the_users_git_identity() {
        let args = commit_git_args("ship");
        assert_eq!(args, ["commit", "-m", "ship"]);
        assert!(args.iter().all(|arg| !arg.contains("user.email") && !arg.contains("user.name")));
    }
}
