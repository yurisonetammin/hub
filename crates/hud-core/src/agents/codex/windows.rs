//! Windows-specific Codex binary discovery (Codex Desktop AppData runtime,
//! running process / shortcut / registry, sandbox bin, npm/pnpm/scoop/PATH)
//! and hidden-window `app-server` process spawning.
use crate::agents::crypto::{find_installed_exe, find_running_exe, find_shortcut_exe};
use crate::agents::types::ScanContext;
use std::collections::HashSet;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::SystemTime;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Spawns `<executable> app-server --listen stdio://` hidden with `CREATE_NO_WINDOW`.
pub fn spawn_app_server(executable: &Path, codex_home: &Path) -> std::io::Result<Child> {
    let is_batch = executable
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let mut cmd = if is_batch {
        let mut c = Command::new("cmd.exe");
        c.arg("/C").arg(executable).args(["app-server", "--listen", "stdio://"]);
        c
    } else {
        let mut c = Command::new(executable);
        c.args(["app-server", "--listen", "stdio://"]);
        c
    };
    cmd.env("CODEX_HOME", codex_home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
}

/// Discovers candidate `codex` executables on Windows in priority order.
pub fn find_codex_executables(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        if p.is_file() {
            let key = p.to_string_lossy().to_ascii_lowercase();
            if seen.insert(key) {
                out.push(p);
            }
        }
    };

    if let Some(explicit) = std::env::var_os("CODEX_EXE").filter(|s| !s.is_empty()) {
        push(PathBuf::from(explicit));
    }

    // 1. Live Desktop / shortcut / registry Codex.exe or ChatGPT.exe -> resources/codex.exe
    for exe_name in ["Codex.exe", "ChatGPT.exe"] {
        for found in [
            find_running_exe(exe_name),
            find_shortcut_exe(exe_name),
            find_installed_exe(exe_name.trim_end_matches(".exe"), exe_name),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(parent) = found.parent() {
                push(parent.join("resources").join("codex.exe"));
                push(parent.join("codex.exe"));
            }
        }
    }

    // 2. Codex Desktop relocated runtime cache: %LOCALAPPDATA%\OpenAI\Codex\bin\<16-hex>\codex.exe
    let local_app = ctx
        .local_appdata
        .clone()
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| ctx.primary_home.as_ref().map(|h| h.join("AppData/Local")));
    if let Some(ref local) = local_app {
        let bin_root = local.join("OpenAI").join("Codex").join("bin");
        let mut cached: Vec<(SystemTime, PathBuf)> = fs::read_dir(&bin_root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name();
                let s = name.to_str()?;
                if s.len() != 16 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
                let exe = e.path().join("codex.exe");
                let meta = fs::metadata(&exe).ok()?;
                if !meta.is_file() || meta.len() == 0 {
                    return None;
                }
                Some((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), exe))
            })
            .collect();
        cached.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        for (_, exe) in cached {
            push(exe);
        }
        for app in ["Codex", "ChatGPT"] {
            push(local.join("Programs").join(app).join("resources").join("codex.exe"));
        }
    }

    // 3. Program Files Codex / ChatGPT installations
    let pf = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    for app in ["Codex", "ChatGPT"] {
        push(pf.join(app).join("resources").join("codex.exe"));
    }

    // 4. Codex CLI sandbox-bin & package manager shim folders + PATH
    let mut dirs = Vec::new();
    for home in &ctx.homes {
        push(home.join(".codex").join(".sandbox-bin").join("codex.exe"));
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".bun").join("bin"));
        dirs.push(home.join("scoop").join("shims"));
    }
    if let Some(ref appdata) = ctx.appdata {
        dirs.push(appdata.join("npm"));
    }
    if let Some(ref local) = local_app {
        dirs.push(local.join("pnpm"));
        dirs.push(local.join("Volta").join("bin"));
        dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }
    for dir in dirs {
        for name in ["codex.exe", "codex.cmd", "codex.bat"] {
            push(dir.join(name));
        }
    }
    out
}
