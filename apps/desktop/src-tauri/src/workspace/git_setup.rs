//! `.agent-hud/worktree.json` may copy ignored files. Commands run only after
//! the person trusts that exact file digest.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Deserialize, Default)]
pub struct Setup {
    #[serde(default, rename = "copyFiles")]
    pub copy_files: Vec<String>,
    #[serde(default, rename = "symlinkDirs")]
    pub symlink_dirs: Vec<String>,
    #[serde(default, rename = "setupCommands")]
    pub setup_commands: Vec<String>,
}

pub fn parse(text: &str) -> Result<Setup, String> {
    serde_json::from_str(text).map_err(|error| error.to_string())
}

pub fn digest(text: &str) -> String {
    let bytes = Sha256::digest(text.as_bytes());
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn apply(root: &Path, destination: &Path, setup: &Setup, trusted: bool) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    for relative in setup.copy_files.iter().chain(setup.symlink_dirs.iter()) {
        if relative.contains("..") || relative.is_empty() {
            return Err("The worktree setup tried to copy a path outside the repository.".into());
        }
        let source = root.join(relative);
        if source.is_file() {
            let target = destination.join(relative);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            fs::copy(&source, &target).map_err(|error| error.to_string())?;
            notes.push(format!("copied {relative}"));
        }
    }
    if !setup.setup_commands.is_empty() && !trusted {
        notes.push("setup commands are waiting for trust".into());
        return Ok(notes);
    }
    for command in &setup.setup_commands {
        run_command(destination, command)?;
        notes.push(format!("ran {command}"));
    }
    Ok(notes)
}

fn run_command(cwd: &Path, command: &str) -> Result<(), String> {
    let mut parts = command.split_whitespace();
    let program = parts.next().filter(|program| !program.is_empty() && program.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')).ok_or("The setup command must name a program.")?;
    let status = Command::new(program).args(parts).current_dir(cwd).status().map_err(|error| error.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("{command} exited with {status}")) }
}

pub fn read_config(root: &Path) -> Option<(String, Setup)> {
    let path = root.join(".agent-hud").join("worktree.json");
    let text = fs::read_to_string(path).ok()?;
    parse(&text).ok().map(|setup| (text, setup))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn copies_env_and_holds_commands_until_trusted() {
        let dir = TempDir::new().unwrap();
        let dest = TempDir::new().unwrap();
        fs::write(dir.path().join(".env"), "TOKEN=1\n").unwrap();
        let setup = parse(r#"{"copyFiles":[".env"],"symlinkDirs":[],"setupCommands":["pnpm install"]}"#).unwrap();
        let held = apply(dir.path(), dest.path(), &setup, false).unwrap();
        assert_eq!(fs::read_to_string(dest.path().join(".env")).unwrap(), "TOKEN=1\n");
        assert!(held.iter().any(|note| note.contains("waiting")));
        let trusted_setup = parse(r#"{"setupCommands":["git --version"]}"#).unwrap();
        let trusted = apply(dir.path(), dest.path(), &trusted_setup, true).unwrap();
        assert!(trusted.iter().any(|note| note.contains("ran git --version")));
        assert_ne!(digest("a"), digest("b"));
    }
}
