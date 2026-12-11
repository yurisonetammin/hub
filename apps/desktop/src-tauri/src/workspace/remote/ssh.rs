//! Read-only Git queries over OpenSSH. OpenSSH joins remote argv for its shell;
//! therefore every dynamic word is validated before leaving the local process.

use std::{
    io::Read,
    net::Ipv6Addr,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

use crate::workspace::{
    bounded, canonical_id,
    store::{error, id, time, values},
    Store,
};

fn valid_target(target: &str) -> Result<&str, String> {
    let target = bounded(target, 200)?;
    let (user, host) = match target.split_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, target),
    };
    let valid_label = |label: &str| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    let valid_user = user.is_none_or(|user| {
        !user.is_empty()
            && !user.starts_with('-')
            && user
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    });
    let host = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host);
    if !valid_user
        || !(host.parse::<Ipv6Addr>().is_ok() || host.trim_end_matches('.').split('.').all(valid_label))
    {
        return Err("Enter a host or user@host without SSH options.".into());
    }
    Ok(target)
}

fn repo_path(path: &str) -> Result<&str, String> {
    let path = bounded(path, 500)?;
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.split('/').any(|part| matches!(part, "." | ".."))
        || !path
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte))
    {
        return Err("Enter an absolute remote repository path using letters, digits, slashes, dots, underscores or hyphens.".into());
    }
    Ok(path)
}

pub(super) fn list(store: &Store) -> Result<Value, String> {
    let db = store.connect()?;
    let hosts = values(
        &db,
        "SELECT json_object('id',id,'name',name,'target',ssh_target,'port',port,
        'status',status,'lastSeen',last_seen_at) FROM remote_host ORDER BY name",
        [],
    )?;
    let projects = values(&db,"SELECT json_object('id',p.id,'name',p.name,'host',p.host_id,'path',p.remote_path,
        'rooms',(SELECT json_group_array(id) FROM room WHERE project=p.id)) FROM project p WHERE p.host_id<>'local'",[])?;
    Ok(json!({"hosts":hosts,"projects":projects}))
}

pub(super) fn save(
    store: &Store,
    host: Option<&str>,
    name: &str,
    target: &str,
    port: u16,
) -> Result<Value, String> {
    let name = bounded(name, 80)?;
    let target = valid_target(target)?;
    if port == 0 {
        return Err("Choose an SSH port between 1 and 65535.".into());
    }
    let db = store.connect()?;
    if let Some(host) = host {
        let host = canonical_id(host)?;
        let changed = db.execute("UPDATE remote_host SET name=?2,ssh_target=?3,port=?4,status='unknown',last_seen_at=NULL WHERE id=?1",
            params![host,name,target,port]).map_err(error)?;
        if changed == 0 {
            return Err("That SSH host is unavailable.".into());
        }
    } else {
        db.execute("INSERT INTO remote_host(id,name,ssh_target,port,auth_mode,status) VALUES(?1,?2,?3,?4,'key','unknown')",
            params![id(),name,target,port]).map_err(error)?;
    }
    list(store)
}

pub(super) fn delete(store: &Store, host: &str) -> Result<Value, String> {
    let host = canonical_id(host)?;
    let mut db = store.connect()?;
    let tx = db.transaction().map_err(error)?;
    tx.execute(
        "UPDATE project SET host_id='local',remote_path=NULL WHERE host_id=?1",
        [&host],
    )
    .map_err(error)?;
    tx.execute("DELETE FROM remote_host WHERE id=?1", [host])
        .map_err(error)?;
    tx.commit().map_err(error)?;
    list(store)
}

fn host_config(store: &Store, host: &str) -> Result<(String, u16), String> {
    let host = canonical_id(host)?;
    store
        .connect()?
        .query_row(
            "SELECT ssh_target,port FROM remote_host WHERE id=?1",
            [host],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(error)?
        .ok_or_else(|| "Choose an SSH host.".into())
}

pub(super) fn bind(
    store: &Store,
    room: &str,
    host: Option<&str>,
    path: Option<&str>,
) -> Result<Value, String> {
    let room = canonical_id(room)?;
    let project = store.project_of_room(&room)?;
    let db = store.connect()?;
    let host = host.map(canonical_id).transpose()?;
    let path = if host.is_some() {
        Some(repo_path(path.ok_or("Choose a remote repository path.")?)?)
    } else {
        None
    };
    let changed = db
        .execute(
            "UPDATE project SET host_id=COALESCE(?2,'local'),remote_path=?3 WHERE id=?1
        AND (?2 IS NULL OR EXISTS(SELECT 1 FROM remote_host WHERE id=?2))",
            params![project, host, path],
        )
        .map_err(error)?;
    if changed == 0 {
        return Err("Choose an active SSH host.".into());
    }
    store.touch_room(&room);
    list(store)
}

pub(super) fn test(store: &Store, host: &str) -> Result<Value, String> {
    let (target, port) = host_config(store, host)?;
    let result = execute(&target, port, None, &["git", "--version"]);
    let db = store.connect()?;
    let status = if result.is_ok() { "online" } else { "offline" };
    db.execute(
        "UPDATE remote_host SET status=?2,last_seen_at=CASE WHEN ?2='online' THEN ?3 ELSE last_seen_at END
        WHERE id=?1 AND ssh_target=?4 AND port=?5",
        params![host, status, time(), target, port],
    )
    .map_err(error)?;
    Ok(json!({"status":status,"detail":result.unwrap_or_else(|message| message)}))
}

pub(super) fn inspect(store: &Store, host: &str, path: &str) -> Result<Value, String> {
    let (target, port) = host_config(store, host)?;
    let path = repo_path(path)?;
    let run = |args: &[&str]| execute(&target, port, Some(path), args);
    let status = run(&["status", "--short", "--branch", "--untracked-files=normal", "--"])?;
    let stat = run(&["diff", "--no-ext-diff", "--no-textconv", "--stat", "HEAD", "--"])?;
    let branch = run(&["rev-parse", "--abbrev-ref", "HEAD"])?;
    let worktrees = run(&["worktree", "list", "--porcelain"])?;
    Ok(json!({"status":status,"stat":stat,"branch":branch,"worktrees":worktrees}))
}

fn command_for(target: &str, port: u16, path: Option<&str>, words: &[&str]) -> Result<Command, String> {
    let mut command = Command::new("ssh.exe");
    command.args([
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-o",
        "ConnectTimeout=6",
        "-o",
        "IdentitiesOnly=no",
        "-o",
        "ForwardAgent=no",
        "-o",
        "ClearAllForwardings=yes",
        "-p",
        &port.to_string(),
        "--",
        valid_target(target)?,
    ]);
    if let Some(path) = path {
        command.args([
            "git",
            "--no-pager",
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "-C",
            repo_path(path)?,
        ]);
    }
    // Call sites supply immutable Git subcommands and options only.
    command
        .args(words)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    hud_platform_win::process::configure_no_window(&mut command);
    Ok(command)
}

fn execute(target: &str, port: u16, path: Option<&str>, words: &[&str]) -> Result<String, String> {
    let mut child = command_for(target, port, path, words)?
        .spawn()
        .map_err(|_| "OpenSSH client (ssh.exe) could not be started.")?;
    let output = child.stdout.take().ok_or("SSH output is unavailable.")?;
    let reader = std::thread::spawn(move || -> Result<String, String> {
        let mut bytes = Vec::new();
        output
            .take(64 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() > 64 * 1024 {
            return Err("The remote Git output exceeded 64 KB.".into());
        }
        Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
    });
    let deadline = Instant::now() + Duration::from_secs(12);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(30)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break Err("SSH or Git did not respond in time.");
            }
        }
    };
    let output = reader
        .join()
        .map_err(|_| "Could not read the remote Git result.")??;
    if status?.success() {
        Ok(output)
    } else {
        Err("SSH or Git failed. Check the host key, SSH agent and repository path.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_rejects_option_injection_and_shell_metacharacters() {
        for target in [
            "-Fconfig",
            "user@-oProxy",
            "host -o option",
            "test@host;whoami",
            "host$USER",
            "dev@@gpu",
            "evil/host",
            "example.org\nother",
            "bad@-host",
            "host:22",
            "host%ZONE",
            "-user@gpu",
        ] {
            assert!(valid_target(target).is_err(), "{target}");
        }
        for path in [
            "relative",
            "/repo/../elsewhere",
            "//repo",
            "/repo;id",
            "/a$(id)",
            "/a b",
            "/a\\b",
            "/a*",
        ] {
            assert!(repo_path(path).is_err(), "{path}");
        }
        let cmd = command_for(
            "dev@gpu-box",
            2222,
            Some("/home/dev/project"),
            &["status", "--short"],
        )
        .unwrap();
        assert!(cmd.get_args().any(|arg| arg == "BatchMode=yes"));
        assert!(cmd
            .get_args()
            .any(|arg| arg == "StrictHostKeyChecking=accept-new"));
        assert_eq!(cmd.get_args().last().unwrap(), "--short");
    }
}
