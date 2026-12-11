//! Hidden per-turn checkpoints. They use a temporary index so the user's
//! `.git/index` and working history stay untouched until a restore is requested.

use std::fs;
use std::path::Path;

use super::git::{git, git_env};

const IDENTITY: &[(&str, &str)] = &[
    ("GIT_AUTHOR_NAME", "Agent HUD"),
    ("GIT_AUTHOR_EMAIL", "hud@example.com"),
    ("GIT_COMMITTER_NAME", "Agent HUD"),
    ("GIT_COMMITTER_EMAIL", "hud@example.com"),
];

pub fn snapshot(root: &Path, chat: &str, seq: u64) -> Result<String, String> {
    let index_path = root.join(".git").join("index");
    let before = fs::read(&index_path).ok();
    let status_before = git(root, &["status", "--porcelain"])?;
    let index_file = std::env::temp_dir().join(format!("hud-index-{}", uuid::Uuid::new_v4()));
    let index = index_file.to_str().ok_or("The temporary git index path is not valid.")?;
    let mut env = vec![("GIT_INDEX_FILE", index)];
    env.extend(IDENTITY.iter().copied());
    git_env(root, &["read-tree", "HEAD"], &env)?;
    git_env(root, &["add", "-A"], &env)?;
    let tree = git_env(root, &["write-tree"], &env)?;
    let tree = tree.trim();
    let message = format!("agent-hud {chat} {seq}");
    let commit = git_env(root, &["commit-tree", tree, "-m", &message], IDENTITY)?;
    let commit = commit.trim().to_owned();
    let reference = format!("refs/agent-hud/checkpoints/{chat}/{seq}");
    git_env(root, &["update-ref", &reference, &commit], IDENTITY)?;
    let _ = fs::remove_file(&index_file);
    let after = fs::read(&index_path).ok();
    if before != after || status_before != git(root, &["status", "--porcelain"])? {
        return Err("The checkpoint touched the real git index.".into());
    }
    Ok(commit)
}

pub fn restore(root: &Path, reference: &str) -> Result<(), String> {
    let _ = snapshot(root, "before-restore", 0);
    git(root, &["restore", "--source", reference, "--worktree", "--staged", "."])?;
    let extras = git(root, &["ls-files", "--others", "--exclude-standard"])?;
    for relative in extras.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let path = root.join(relative);
        if path.is_file() {
            fs::remove_file(&path).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

pub fn reference(chat: &str, seq: u64) -> String {
    format!("refs/agent-hud/checkpoints/{chat}/{seq}")
}

pub fn next_seq(store: &super::store::Store, chat: &str) -> u64 {
    store.next_checkpoint(chat).unwrap_or(1)
}

pub fn remember(store: &super::store::Store, chat: &str, seq: u64, commit: &str) -> Result<(), String> {
    store.save_checkpoint(chat, seq, commit)
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Command {
    Create { room: String, chat: String, seq: u64 },
    Restore { room: String, chat: String, seq: u64 },
    List { room: String, chat: String },
}

pub(crate) fn command(store: &super::store::Store, action: Command) -> Result<serde_json::Value, String> {
    let (room, chat, seq, restore_ref) = match action {
        Command::List { room, chat } => {
            let entry = store.chat(&chat)?;
            if entry.room != room { return Err("That conversation is in another room.".into()); }
            return Ok(serde_json::json!(store.checkpoints(&chat)?));
        }
        Command::Create { room, chat, seq } => (room, chat, seq, false),
        Command::Restore { room, chat, seq } => (room, chat, seq, true),
    };
    let entry = store.chat(&chat)?;
    if entry.room != room { return Err("That conversation is in another room.".into()); }
    let root = Path::new(&entry.cwd);
    if restore_ref {
        restore(root, &reference(&chat, seq))?;
        Ok(serde_json::json!(true))
    } else {
        let commit = snapshot(root, &chat, seq)?;
        remember(store, &chat, seq, &commit)?;
        Ok(serde_json::json!({ "commit": commit }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::process::Command;

    fn run(root: &Path, args: &[&str]) {
        let status = Command::new("git").current_dir(root).args(args)
            .env("GIT_AUTHOR_NAME", "Agent HUD").env("GIT_AUTHOR_EMAIL", "hud@example.com")
            .env("GIT_COMMITTER_NAME", "Agent HUD").env("GIT_COMMITTER_EMAIL", "hud@example.com")
            .status().unwrap();
        assert!(status.success(), "{args:?}");
    }

    #[test]
    fn checkpoints_do_not_touch_the_index_and_restore_the_file() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        run(root, &["init"]);
        fs::write(root.join("a.txt"), "alpha\n").unwrap();
        run(root, &["add", "a.txt"]);
        run(root, &["commit", "-m", "init"]);
        let first = snapshot(root, "chat", 1).unwrap();
        fs::write(root.join("a.txt"), "beta\n").unwrap();
        fs::write(root.join("gone.txt"), "temp\n").unwrap();
        let _second = snapshot(root, "chat", 2).unwrap();
        restore(root, &reference("chat", 1)).unwrap();
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap().replace("\r\n", "\n"), "alpha\n");
        assert!(!root.join("gone.txt").exists(), "restore left a file created after the checkpoint");
        let status = git(root, &["status", "--porcelain"]).unwrap();
        assert!(!status.contains("a.txt"), "{status}");
        assert!(!status.contains("gone.txt"), "{status}");
        assert!(!first.is_empty());
    }

    #[test]
    fn checkpoint_sequence_does_not_restart_when_the_store_reopens() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("ws.sqlite");
        let store = crate::workspace::store::Store::initialize(path.clone()).unwrap();
        let room = store.open_project(dir.path(), "Main").unwrap();
        let chat = store.create_chat(&room, "Codex", dir.path().to_str().unwrap(), "codex").unwrap();
        assert_eq!(next_seq(&store, &chat), 1);
        remember(&store, &chat, 4, "abc").unwrap();
        let reopened = crate::workspace::store::Store::initialize(path).unwrap();
        assert_eq!(next_seq(&reopened, &chat), 5);
        let listed = reopened.checkpoints(&chat).unwrap();
        assert_eq!(listed[0]["seq"], 4);
    }
}
