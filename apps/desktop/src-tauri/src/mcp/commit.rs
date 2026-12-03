//! The commit a sender's folder is at, read before the journal lock is taken.
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Commit {
    pub head: String,
    pub dirty: bool,
}

pub(super) fn read(folder: &Path) -> Option<Commit> {
    if !folder.ancestors().any(|dir| dir.join(".git").exists()) {
        return None;
    }
    let mut command = Command::new("git");
    command
        .args([
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=no",
            "--ignore-submodules=dirty",
        ])
        .current_dir(folder)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000);
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        out
    });
    let began = Instant::now();
    let wait = Duration::from_secs(1);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if began.elapsed() >= wait => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    parse(&String::from_utf8_lossy(&reader.join().ok()?))
}

fn parse(status: &str) -> Option<Commit> {
    let mut head = None;
    let mut dirty = false;
    for line in status.lines() {
        if let Some(oid) = line.strip_prefix("# branch.oid ") {
            head = oid
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
                .then(|| oid.chars().take(8).collect::<String>())
                .filter(|head| head.len() == 8);
        } else if !line.is_empty() && !line.starts_with('#') {
            dirty = true;
        }
    }
    Some(Commit { head: head?, dirty })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_names_eight_digits_and_any_other_line_is_dirty() {
        let clean = "# branch.oid 882cfc85a1b2c3d4e5f6\n# branch.head main\n";
        assert_eq!(parse(clean), Some(Commit { head: "882cfc85".into(), dirty: false }));
        let changed = format!("{clean}1 .M N... 100644 100644 100644 aaa bbb src/lib.rs\n");
        assert_eq!(parse(&changed).map(|commit| commit.dirty), Some(true));
        assert_eq!(parse("# branch.oid (initial)\n"), None);
    }
}
