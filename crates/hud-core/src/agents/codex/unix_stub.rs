use crate::agents::types::ScanContext;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub fn spawn_app_server(executable: &Path, codex_home: &Path) -> std::io::Result<Child> {
    Command::new(executable)
        .args(["app-server", "--listen", "stdio://"])
        .env("CODEX_HOME", codex_home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

pub fn find_codex_executables(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut dirs = Vec::new();
    for home in &ctx.homes {
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".bun/bin"));
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }
    for dir in dirs {
        let p = dir.join("codex");
        if p.is_file() && seen.insert(p.clone()) {
            out.push(p);
        }
    }
    out
}
