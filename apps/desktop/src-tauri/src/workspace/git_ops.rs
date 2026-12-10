//! Worktree lifecycle beyond the original create/list pair.

use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;

use super::{git, git_setup, managed, store::Store, terminal};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    Branches { room: String },
    Create { room: String, #[serde(default)] branch: Option<String>, #[serde(default)] base: Option<String> },
    Remove { room: String, path: String, #[serde(default)] force: bool },
    Prune { room: String },
    Status { room: String },
    TrustSetup { room: String, accept: bool },
}

pub(crate) fn command(store: &Store, service: &managed::Service, action: Action) -> Result<Value, String> {
    match action {
        Action::Branches { room } => {
            let root = store.root(&room)?;
            let text = git::git(Path::new(&root), &["branch", "--list"])?;
            Ok(json!({ "branches": text.lines().map(|line| line.trim().trim_start_matches("* ").to_owned()).filter(|line| !line.is_empty()).collect::<Vec<_>>() }))
        }
        Action::Create { room, branch, base } => {
            let root = store.root(&room)?;
            let root = Path::new(&root);
            let name = branch.unwrap_or_else(|| format!("hud/{}", &uuid::Uuid::new_v4().simple().to_string()[..12]));
            let base = base.unwrap_or_else(|| "HEAD".into());
            let directory = store.0.parent().ok_or("Could not locate the data directory.")?.join("worktrees").join(name.replace('/', "-"));
            let parent = directory.parent().map(std::path::Path::to_path_buf).unwrap_or_else(|| directory.clone());
            hud_platform_win::acl::private_directory(&parent)?;
            git::git(root, &["-c", "core.hooksPath=NUL", "worktree", "add", "-b", &name, directory.to_str().ok_or("Invalid worktree path.")?, &base])?;
            let mut needs_trust = false;
            if let Some((text, setup)) = git_setup::read_config(root) {
                let trusted = store.trust_setup(&root.to_string_lossy(), &git_setup::digest(&text), false)?;
                needs_trust = !trusted && !setup.setup_commands.is_empty();
                git_setup::apply(root, &directory, &setup, trusted)?;
            }
            Ok(json!({ "path": directory, "branch": name, "needsTrust": needs_trust }))
        }
        Action::Remove { room, path, force } => {
            for chat in store.chats(&room)? {
                if chat["cwd"].as_str() == Some(path.as_str()) {
                    if let Some(id) = chat["id"].as_str() { service.evict(id); }
                }
            }
            terminal::close_under(&path);
            let root = store.root(&room)?;
            let mut args = vec!["worktree", "remove"];
            if force { args.push("--force"); }
            args.push(path.as_str());
            git::git(Path::new(&root), &args)?;
            Ok(json!(true))
        }
        Action::Prune { room } => {
            git::git(Path::new(&store.root(&room)?), &["worktree", "prune"])?;
            Ok(json!(true))
        }
        Action::Status { room } => {
            let text = git::git(Path::new(&store.root(&room)?), &["status", "--short", "--branch"])?;
            Ok(json!({ "status": text }))
        }
        Action::TrustSetup { room, accept } => {
            let root = store.root(&room)?;
            let root = Path::new(&root);
            let Some((text, setup)) = git_setup::read_config(root) else { return Err("This repository has no worktree setup.".into()); };
            let trusted = store.trust_setup(&root.to_string_lossy(), &git_setup::digest(&text), accept)?;
            if trusted {
                let root_real = root.canonicalize().ok();
                for tree in git::list(root).unwrap_or_default() {
                    if root_real.as_ref().is_some_and(|root| tree.path.canonicalize().ok().as_ref() == Some(root)) { continue; }
                    git_setup::apply(root, &tree.path, &setup, true)?;
                }
            }
            Ok(json!({ "trusted": trusted }))
        }
    }
}
