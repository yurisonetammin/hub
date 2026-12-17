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

#[allow(dead_code)]
pub fn restore(root: &Path, reference: &str) -> Result<(), String> {
    let _ = (root, reference);
    Err("Preview the restore before writing it back.".into())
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
    Preview { room: String, chat: String, seq: u64 },
    Restore {
        room: String,
        chat: String,
        seq: u64,
        #[serde(default)]
        preview: String,
        #[serde(default)]
        baseline: String,
    },
    List { room: String, chat: String },
}

pub(crate) fn command(store: &super::store::Store, action: Command) -> Result<serde_json::Value, String> {
    let (room, chat, seq, preview, baseline, restore_ref) = match action {
        Command::List { room, chat } => {
            let entry = store.chat(&chat)?;
            if entry.room != room { return Err("That conversation is in another room.".into()); }
            return Ok(serde_json::json!(store.checkpoints(&chat)?));
        }
        Command::Preview { room, chat, seq } => {
            let entry = store.chat(&chat)?;
            if entry.room != room { return Err("That conversation is in another room.".into()); }
            return Ok(serde_json::to_value(super::checkpoint_preview::inspect(Path::new(&entry.cwd), &reference(&chat, seq))?).unwrap_or_default());
        }
        Command::Create { room, chat, seq } => (room, chat, seq, String::new(), String::new(), false),
        Command::Restore { room, chat, seq, preview, baseline } => (room, chat, seq, preview, baseline, true),
    };
    let entry = store.chat(&chat)?;
    if entry.room != room { return Err("That conversation is in another room.".into()); }
    let root = Path::new(&entry.cwd);
    if restore_ref {
        if preview.is_empty() || baseline.is_empty() {
            return Err("Preview the restore before writing it back.".into());
        }
        super::checkpoint_preview::apply(root, &reference(&chat, seq), &preview, &baseline)?;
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
        assert!(restore(root, &reference("chat", 1)).is_err());
        let report = super::super::checkpoint_preview::inspect(root, &reference("chat", 1)).unwrap();
        assert!(report.impact.iter().any(|path| path == "a.txt"), "{:?}", report.impact);
        assert!(super::super::checkpoint_preview::apply(root, &reference("chat", 1), "stale", &report.baseline).is_err());
        assert!(root.join("gone.txt").exists(), "a rejected restore must keep untracked files");
        super::super::checkpoint_preview::apply(root, &reference("chat", 1), &report.digest, &report.baseline).unwrap();
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap().replace("\r\n", "\n"), "alpha\n");
        assert!(root.join("gone.txt").exists(), "restore must not delete untracked files");
        let status = git(root, &["status", "--porcelain"]).unwrap();
        assert!(!status.contains("a.txt"), "{status}");
        assert!(status.contains("gone.txt"), "{status}");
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

    #[test]
    fn a_later_edit_or_index_change_invalidates_the_preview() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        run(root, &["init"]);
        fs::write(root.join("a.txt"), "alpha\n").unwrap();
        run(root, &["add", "a.txt"]);
        run(root, &["commit", "-m", "init"]);
        let _ = snapshot(root, "chat", 1).unwrap();
        fs::write(root.join("a.txt"), "edit one\n").unwrap();
        let first = super::super::checkpoint_preview::inspect(root, &reference("chat", 1)).unwrap();
        fs::write(root.join("a.txt"), "edit two\n").unwrap();
        let second = super::super::checkpoint_preview::inspect(root, &reference("chat", 1)).unwrap();
        assert_ne!(first.digest, second.digest);
        assert_ne!(first.baseline, second.baseline);
        assert!(super::super::checkpoint_preview::apply(root, &reference("chat", 1), &first.digest, &first.baseline).is_err());
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap().replace("\r\n", "\n"), "edit two\n");
        run(root, &["add", "a.txt"]);
        fs::write(root.join("a.txt"), "edit two\n").unwrap();
        let staged = super::super::checkpoint_preview::inspect(root, &reference("chat", 1)).unwrap();
        assert_ne!(second.digest, staged.digest, "staging the same text through a different index must change the preview");
    }

    #[test]
    fn unicode_paths_change_the_preview_without_touching_other_states() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        run(root, &["init"]);
        run(root, &["config", "core.quotepath", "true"]);
        fs::write(root.join("a.txt"), "alpha\n").unwrap();
        fs::write(root.join("文件.txt"), "1\n").unwrap();
        fs::write(root.join("my file.txt"), "space\n").unwrap();
        fs::write(root.join("b.txt"), "beta\n").unwrap();
        fs::write(root.join("c.txt"), "gamma\n").unwrap();
        run(root, &["add", "."]);
        run(root, &["commit", "-m", "init"]);
        fs::write(root.join("b.txt"), "staged\n").unwrap();
        run(root, &["add", "b.txt"]);
        fs::write(root.join("c.txt"), "unstaged\n").unwrap();
        let _ = snapshot(root, "chat", 1).unwrap();
        let same = super::super::checkpoint_preview::inspect(root, &reference("chat", 1)).unwrap();
        fs::write(root.join("文件.txt"), "2\n").unwrap();
        let changed = super::super::checkpoint_preview::inspect(root, &reference("chat", 1)).unwrap();
        assert_ne!(same.digest, changed.digest);
        assert!(changed.impact.iter().any(|path| path == "文件.txt"), "{:?}", changed.impact);
        assert!(changed.impact.iter().all(|path| !path.contains('"') && !path.contains('\\')));
        super::super::checkpoint_preview::apply(root, &reference("chat", 1), &changed.digest, &changed.baseline).unwrap();
        assert_eq!(fs::read_to_string(root.join("文件.txt")).unwrap().replace("\r\n", "\n"), "1\n");
        let staged = git(root, &["diff", "--cached", "--name-only", "-z"]).unwrap();
        let unstaged = git(root, &["diff", "--name-only", "-z"]).unwrap();
        assert!(staged.split('\0').any(|path| path == "b.txt"), "{staged:?}");
        assert!(unstaged.split('\0').any(|path| path == "c.txt"), "{unstaged:?}");
    }

    #[test]
    fn restores_renamed_path_and_preserves_untracked_directory() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        run(root, &["init"]);
        run(root, &["config", "core.quotepath", "true"]);
        fs::write(root.join("文件.txt"), "1\n").unwrap();
        run(root, &["add", "."]);
        run(root, &["commit", "-m", "init"]);
        let _ = snapshot(root, "chat", 1).unwrap();
        run(root, &["mv", "文件.txt", "新 文件.txt"]);
        let before = git(root, &["status", "--porcelain", "-z"]).unwrap();
        let preview = super::super::checkpoint_preview::inspect(root, &reference("chat", 1)).unwrap();
        assert!(preview.impact.iter().any(|path| path == "新 文件.txt"), "{:?}", preview.impact);
        assert!(preview.impact.iter().all(|path| path != "文件.txt"));
        assert_eq!(git(root, &["status", "--porcelain", "-z"]).unwrap(), before);
        assert_eq!(preview.renames, vec![("新 文件.txt".to_owned(), "文件.txt".to_owned())]);
        super::super::checkpoint_preview::apply(root, &reference("chat", 1), &preview.digest, &preview.baseline).unwrap();
        assert!(!root.join("新 文件.txt").exists());
        assert_eq!(fs::read_to_string(root.join("文件.txt")).unwrap().trim(), "1");
        assert_eq!(git(root, &["status", "--porcelain"]).unwrap(), "");
        fs::create_dir(root.join("notes")).unwrap();
        fs::write(root.join("notes").join("a.txt"), "note\n").unwrap();
        let nested = super::super::checkpoint_preview::inspect(root, &reference("chat", 1)).unwrap();
        assert!(nested.impact.iter().all(|path| path != "notes" && path != "notes/"), "{:?}", nested.impact);
        assert_eq!(fs::read_to_string(root.join("notes").join("a.txt")).unwrap().replace("\r\n", "\n"), "note\n");
    }

    #[test]
    fn a_rename_cannot_overwrite_a_new_file_at_the_original_path() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        run(root, &["init"]);
        fs::write(root.join("old.txt"), "tracked").unwrap();
        run(root, &["add", "."]);
        run(root, &["commit", "-m", "initial"]);
        run(root, &["mv", "old.txt", "new.txt"]);
        fs::write(root.join("old.txt"), "new work").unwrap();
        let report = super::super::checkpoint_preview::inspect(root, "HEAD").unwrap();
        assert!(!report.conflicts.is_empty());
        assert!(super::super::checkpoint_preview::apply(root, "HEAD", &report.digest, &report.baseline).is_err());
        assert_eq!(fs::read_to_string(root.join("old.txt")).unwrap(), "new work");
        assert_eq!(fs::read_to_string(root.join("new.txt")).unwrap(), "tracked");
    }
}
