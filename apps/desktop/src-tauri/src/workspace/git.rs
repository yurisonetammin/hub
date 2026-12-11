use serde::Serialize;
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
use uuid::Uuid;

#[derive(Serialize)]
pub(super) struct Worktree {
    pub path: PathBuf,
    pub branch: Option<String>,
}

pub(super) fn contains(cwd: &str, root: &str) -> bool {
    let Ok(cwd) = Path::new(cwd).canonicalize() else {
        return false;
    };
    let root = Path::new(root);
    if root.canonicalize().is_ok_and(|root| cwd.starts_with(root)) {
        return true;
    }
    checkout_paths(root).iter().any(|path| cwd.starts_with(path))
}

pub(super) fn checkout_paths(root: &Path) -> Vec<PathBuf> {
    let mut paths = root.canonicalize().into_iter().collect::<Vec<_>>();
    paths.extend(
        list(root)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|tree| tree.path.canonicalize().ok()),
    );
    paths
}

pub(super) fn list(root: &Path) -> Result<Vec<Worktree>, String> {
    require_checkout_root(root)?;
    let output = git(root, &["worktree", "list", "--porcelain", "-z"])?;
    Ok(output
        .split("\0\0")
        .filter_map(|record| {
            let mut fields = record.split('\0');
            let path = PathBuf::from(fields.next()?.strip_prefix("worktree ")?);
            let mut branch = None;
            for field in fields {
                if field == "bare" || field.starts_with("prunable") {
                    return None;
                }
                if let Some(name) = field.strip_prefix("branch refs/heads/") {
                    branch = Some(name.to_owned());
                }
            }
            path.is_dir().then_some(Worktree { path, branch })
        })
        .collect())
}

pub(super) fn create(root: &Path, workspace_path: &Path) -> Result<Worktree, String> {
    create_at(root, workspace_path, "HEAD")
}

pub(super) fn create_at(root: &Path, workspace_path: &Path, base: &str) -> Result<Worktree, String> {
    require_checkout_root(root)?;
    let directory = workspace_path
        .parent()
        .ok_or("Could not locate the Agent HUD data directory.")?
        .join("worktrees");
    hud_platform_win::acl::private_directory(&directory)?;
    let id = Uuid::new_v4().simple().to_string();
    let directory = crate::mcp::directory_exists(&directory).ok_or("Could not resolve the worktree directory.")?;
    let path = directory.join(&id);
    let branch = format!("codex/agent-hud-{}", &id[..12]);
    let target = path.to_str().ok_or("This worktree path cannot be used by Git.")?;
    git(
        root,
        &[
            "-c",
            "core.hooksPath=NUL",
            "worktree",
            "add",
            "-b",
            &branch,
            target,
            base,
        ],
    )?;
    Ok(Worktree {
        path,
        branch: Some(branch),
    })
}

fn require_checkout_root(root: &Path) -> Result<(), String> {
    let top = git(root, &["rev-parse", "--show-toplevel"])?;
    if root
        .canonicalize()
        .ok()
        .zip(Path::new(top.trim()).canonicalize().ok())
        .is_none_or(|(left, right)| left != right)
    {
        return Err("Open the Git repository's root folder to manage its worktrees.".into());
    }
    Ok(())
}

pub(super) fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    git_env(root, args, &[])
}

pub(super) fn git_env(root: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<String, String> {
    let mut command = Command::new("git");
    command.current_dir(root).args(args).creation_flags(0x0800_0000).env("GIT_TERMINAL_PROMPT", "0");
    for (key, value) in env {
        command.env(key, value);
    }
    let response = command.output().map_err(|error| format!("Could not run Git: {error}"))?;
    if !response.status.success() {
        let text = String::from_utf8_lossy(&response.stderr);
        return Err(text.trim().chars().take(600).collect());
    }
    String::from_utf8(response.stdout).map_err(|error| format!("Could not read Git output: {error}"))
}
