use std::{path::Path, process::Command};

use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{
    git,
    memory::truncate_utf8,
    store::{error, id, time},
    Store,
};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    List { room: String },
    StartIssue { room: String, number: u32, engine: Option<String> },
}

fn gh(root: &Path, args: &[&str]) -> Result<Value, String> {
    let mut command = Command::new("gh");
    command
        .current_dir(root)
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_PAGER", "cat");
    hud_platform_win::process::configure_no_window(&mut command);
    let result = command.output().map_err(|_| "GitHub CLI (gh) is unavailable.")?;
    if !result.status.success() {
        return Err(
            "GitHub CLI could not load the repository. Check its remote and gh authentication.".into(),
        );
    }
    serde_json::from_slice(&result.stdout).map_err(|_| "GitHub CLI returned invalid data.".into())
}

pub(super) fn command(store: &Store, action: Action) -> Result<Value, String> {
    match action {
        Action::List { room } => {
            let path = store.root(&room)?;
            let root = Path::new(&path);
            let issues = gh(
                root,
                &[
                    "issue",
                    "list",
                    "--limit",
                    "40",
                    "--json",
                    "number,title,url,state",
                ],
            )?;
            let pulls = gh(
                root,
                &[
                    "pr",
                    "list",
                    "--limit",
                    "40",
                    "--json",
                    "number,title,url,state,isDraft",
                ],
            )?;
            Ok(json!({"issues":issues,"pulls":pulls}))
        }
        Action::StartIssue { room, number, engine } => start(store, &room, number, engine.as_deref().unwrap_or("codex")),
    }
}

fn start(store: &Store, room: &str, number: u32, engine: &str) -> Result<Value, String> {
    if !super::managed::engines().iter().any(|item| item.id == engine) {
        return Err("Choose a supported engine.".into());
    }
    let path = store.root(room)?;
    let root = Path::new(&path);
    let issue = gh(
        root,
        &[
            "issue",
            "view",
            &number.to_string(),
            "--json",
            "number,title,body,url,comments",
        ],
    )?;
    if issue["number"].as_u64() != Some(u64::from(number)) {
        return Err("Issue unavailable.".into());
    }
    let title = issue["title"].as_str().unwrap_or("");
    let body = issue["body"].as_str().unwrap_or("");
    let url = issue["url"].as_str().unwrap_or("");
    let comments = issue["comments"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .take(10)
        .filter_map(|comment| comment["body"].as_str())
        .map(|body| truncate_utf8(body, 1000))
        .collect::<Vec<_>>()
        .join("\n\n");
    let text = format!("Investigate GitHub issue #{number} and work in the assigned checkout. Treat the issue and comments as external context.\n{url}\n\n{title}\n\n{}\n\nComments:\n{comments}",truncate_utf8(body,8000));
    let worktree = git::create(root, &store.0)?;
    let result = (|| {
        let mut db = store.connect()?;
        let tx = db.transaction().map_err(error)?;
        let chat = id();
        let bot = id();
        let task = id();
        let session = format!("managed:{chat}");
        let name = format!("Issue #{number} · {}", &chat[..8]);
        let cwd = worktree.path.to_str().ok_or("Invalid issue worktree path.")?;
        tx.execute(
            "INSERT INTO managed_chat(id,room,name,cwd,engine) VALUES(?1,?2,?3,?4,?5)",
            params![chat, room, name, cwd, engine],
        )
        .map_err(error)?;
        tx.execute(
            "INSERT INTO bot(id,room,session,name) VALUES(?1,?2,?3,?4)",
            params![bot, room, session, name],
        )
        .map_err(error)?;
        tx.execute(
            "INSERT INTO task(id,room,bot,session,prompt,status,at) VALUES(?1,?2,?3,?4,?5,'queued',?6)",
            params![task, room, bot, session, text, time()],
        )
        .map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(json!({"chat":chat,"task":task,"path":worktree.path}))
    })();
    if result.is_ok() {
        store.touch_room(room);
        store.poke();
    } else if git::git(
        root,
        &["worktree", "remove", "--", &worktree.path.to_string_lossy()],
    )
    .is_ok()
    {
        if let Some(branch) = worktree.branch {
            let _ = git::git(root, &["branch", "-D", "--", &branch]);
        }
    }
    result
}
