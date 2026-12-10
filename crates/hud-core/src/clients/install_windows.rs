//! Windows program scan: the shell's `PATH`, npm folders, installers' known
//! folders, the copy the Store package carries, editors' extensions, running
//! processes and Start Menu shortcuts. Cached with a short time-to-live so
//! card builds stay cheap; `scan_client_sync` is the explicit re-probe.
use super::catalog::{catalog, ClientDef};
use super::installation::{Candidate, Scan, SRC_APP, SRC_EXTENSION, SRC_FOLDER, SRC_PATH, SRC_PROCESS, SRC_SHORTCUT, SRC_STORE};
use crate::agents::crypto::{find_running_exe, find_shortcut_exe};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SCAN_TTL: Duration = Duration::from_secs(20);
const MAX_PROBED: usize = 24;

pub use super::install_store_windows::probe_version;

/// Editors built on VS Code keep their extensions in these folders.
const EXTENSION_ROOTS: &[&str] = &[".vscode", ".vscode-insiders", ".cursor", ".windsurf", ".antigravity", ".antigravity-ide", ".trae", ".qoder"];

static SCANS: Mutex<Option<(Instant, HashMap<String, Scan>)>> = Mutex::new(None);
static PROBING: Mutex<bool> = Mutex::new(false);

#[derive(Clone, Copy)]
enum Root {
    Local,
    Home,
}

struct Row {
    exes: &'static [&'static str],
    fixed: &'static [(&'static str, Root, &'static str)],
    /// npm scopes looked for under every `PATH` folder's `node_modules`.
    npm: &'static [&'static str],
    /// Store execution aliases next to `WindowsApps`.
    aliases: &'static [&'static str],
    /// Whether the AppX/MSIX registration is probed for a bundled copy.
    store: bool,
    /// Editor extension prefixes with the exe they carry.
    extensions: &'static [(&'static str, &'static str)],
}

fn row(client: &ClientDef) -> Row {
    match client.id {
        // A self-installed copy (PATH, npm folder) comes before the copy the
        // Store package or the desktop app carries: the person's own install
        // is the one to run.
        "codex" => Row { exes: &["codex.exe"], fixed: &[(".local\\bin\\codex.exe", Root::Home, SRC_FOLDER)], npm: &["@openai/codex"], aliases: &[], store: true, extensions: &[("openai.chatgpt-", "codex.exe")] },
        "codex-desktop" => Row {
            exes: &["ChatGPT.exe", "Codex.exe"],
            fixed: &[
                ("Programs\\Codex\\Codex.exe", Root::Local, SRC_APP),
                ("OpenAI\\Codex\\Codex.exe", Root::Local, SRC_APP),
                ("Programs\\OpenAI\\Codex.exe", Root::Local, SRC_APP),
                ("Programs\\ChatGPT\\ChatGPT.exe", Root::Local, SRC_APP),
                ("OpenAI\\ChatGPT\\ChatGPT.exe", Root::Local, SRC_APP),
            ],
            npm: &[],
            aliases: &["ChatGPT.exe", "Codex.exe"],
            store: true,
            extensions: &[],
        },
        "claude_code" => Row { exes: &["claude.exe"], fixed: &[(".local\\bin\\claude.exe", Root::Home, SRC_FOLDER)], npm: &[], aliases: &[], store: false, extensions: &[("anthropic.claude-code-", "claude.exe")] },
        "claude-desktop" => Row { exes: &[], fixed: &[("AnthropicClaude\\claude.exe", Root::Local, SRC_APP)], npm: &[], aliases: &[], store: false, extensions: &[] },
        // The IDE launcher and the `agy` command line are probed apart and
        // stay the separate clients the catalog already has.
        "antigravity-cli" => Row { exes: &["agy.exe"], fixed: &[("Programs\\Antigravity\\bin\\agy.exe", Root::Local, SRC_APP)], npm: &[], aliases: &[], store: false, extensions: &[] },
        "antigravity" | "antigravity-ide" => Row { exes: if client.id == "antigravity" { &["antigravity.exe"] } else { &[] }, fixed: &[("Programs\\Antigravity\\Antigravity.exe", Root::Local, SRC_APP)], npm: &[], aliases: &[], store: false, extensions: &[] },
        "kimi" => Row { exes: &["kimi.exe"], fixed: &[(".local\\bin\\kimi.exe", Root::Home, SRC_FOLDER)], npm: &[], aliases: &[], store: false, extensions: &[] },
        "kimi-desktop" => Row {
            exes: &[],
            fixed: &[("Programs\\Kimi Code\\Kimi Code.exe", Root::Local, SRC_APP), ("Programs\\Kimi\\Kimi.exe", Root::Local, SRC_APP), ("Kimi\\Kimi Code.exe", Root::Local, SRC_APP)],
            npm: &[],
            aliases: &[],
            store: false,
            extensions: &[],
        },
        _ => Row { exes: client.find.exes, fixed: &[], npm: &[], aliases: &[], store: false, extensions: &[] },
    }
}

pub fn scan_client(client: &ClientDef) -> Scan {
    scan_clients(false).get(client.id).cloned().unwrap_or_default()
}

pub fn scan_client_sync(client: &ClientDef) -> Scan {
    scan_clients(true).remove(client.id).unwrap_or_default()
}

/// The last scan this process kept, with a worker asked to look again when
/// it is older than the time-to-live. A card build never waits for `PATH`,
/// the Store or the extensions: the first build after a start answers from
/// nothing and the worker fills the cache behind it.
pub fn scan_client_cached(client: &ClientDef) -> Scan {
    if let Ok(guard) = SCANS.lock() {
        if let Some((at, scans)) = guard.as_ref() {
            if at.elapsed() < SCAN_TTL {
                return scans.get(client.id).cloned().unwrap_or_default();
            }
        }
    }
    schedule_scans();
    SCANS.lock().ok().and_then(|guard| guard.as_ref().and_then(|(_, scans)| scans.get(client.id).cloned())).unwrap_or_default()
}

/// One worker at a time; the worker does the full job, Store included, so a
/// second cached read never has to ask again.
fn schedule_scans() {
    let Ok(mut probing) = PROBING.lock() else { return };
    if *probing {
        return;
    }
    *probing = true;
    let _ = std::thread::Builder::new().name("hud-client-scan".into()).spawn(|| {
        super::installation::probe_begin();
        let scans = scan_all(true);
        if let Ok(mut guard) = SCANS.lock() {
            *guard = Some((Instant::now(), scans));
        }
        if let Ok(mut probing) = PROBING.lock() {
            *probing = false;
        }
        super::installation::probe_end();
    });
}

fn scan_clients(sync: bool) -> HashMap<String, Scan> {
    if !sync {
        if let Ok(guard) = SCANS.lock() {
            if let Some((at, scans)) = guard.as_ref() {
                if at.elapsed() < SCAN_TTL {
                    return scans.clone();
                }
            }
        }
    }
    let scans = scan_all(sync);
    if let Ok(mut guard) = SCANS.lock() {
        *guard = Some((Instant::now(), scans.clone()));
    }
    scans
}

fn scan_all(sync: bool) -> HashMap<String, Scan> {
    let home = home_dir();
    let dirs = path_dirs();
    let store = super::install_store_windows::store_hits(sync);
    let mut out = HashMap::new();
    for client in catalog() {
        let row = row(&client);
        let mut scan = Scan::default();
        let mut push = |path: PathBuf, source: &'static str| push_candidate(&mut scan, path, source);
        for exe in row.exes {
            for dir in &dirs {
                push(dir.join(exe), SRC_PATH);
            }
        }
        for scope in row.npm {
            for dir in &dirs {
                for rel in npm_subpaths(scope) {
                    push(dir.join(&rel), SRC_FOLDER);
                }
            }
        }
        for (rel, root, source) in row.fixed {
            if let Some(base) = root_path(*root, home.as_deref()) {
                push(base.join(rel), source);
            }
        }
        for alias in row.aliases {
            if let Some(apps) = windows_apps() {
                push(apps.join(alias), SRC_STORE);
            }
        }
        if row.store {
            for path in &store {
                push(path.clone(), SRC_STORE);
            }
        }
        for (prefix, exe) in row.extensions {
            for path in extension_programs(home.as_deref(), prefix, exe) {
                push(path, SRC_EXTENSION);
            }
        }
        for exe in row.exes {
            if let Some(path) = find_running_exe(exe) {
                push(path, SRC_PROCESS);
            }
            if let Some(path) = find_shortcut_exe(exe) {
                push(path, SRC_SHORTCUT);
            }
        }
        out.insert(client.id.to_string(), scan);
    }
    out
}

fn push_candidate(scan: &mut Scan, path: PathBuf, source: &'static str) {
    let text = path.to_string_lossy().into_owned();
    if text.is_empty() || scan.candidates.iter().any(|have| have.path.eq_ignore_ascii_case(&text)) {
        return;
    }
    if scan.probed.len() < MAX_PROBED {
        scan.probed.push(text.clone());
    }
    let usable = path.is_file();
    scan.candidates.push(Candidate { path: text, source, usable, reason: if usable { None } else { Some("missing") } });
}

/// `codex` lays its program two folders deep inside the npm scope.
fn npm_subpaths(scope: &str) -> Vec<String> {
    match scope {
        "@openai/codex" => vec![
            format!("node_modules\\{scope}\\node_modules\\@openai\\codex-win32-x64\\vendor\\x86_64-pc-windows-msvc\\codex\\codex.exe"),
            format!("node_modules\\{scope}\\vendor\\x86_64-pc-windows-msvc\\codex\\codex.exe"),
        ],
        _ => Vec::new(),
    }
}

/// Claude Code's and Codex's editor extensions: the newest version first.
fn extension_programs(home: Option<&Path>, prefix: &str, exe: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in EXTENSION_ROOTS {
        let Some(home) = home else { break };
        let folder = home.join(root).join("extensions");
        let mut versions: Vec<(Vec<u64>, PathBuf)> = std::fs::read_dir(&folder).into_iter().flatten().flatten().filter_map(|entry| {
            let name = entry.file_name();
            let version = name.to_str()?.strip_prefix(prefix)?.trim().to_string();
            Some((version_numbers(&version), entry.path()))
        }).collect();
        versions.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, extension) in versions {
            let native = extension.join("resources").join("native-binary").join(exe);
            if native.is_file() {
                out.push(native);
                continue;
            }
            let mut builds: Vec<PathBuf> = std::fs::read_dir(extension.join("bin")).into_iter().flatten().flatten().map(|entry| entry.path().join(exe)).collect();
            builds.sort();
            out.extend(builds.into_iter().filter(|path| path.is_file()));
        }
    }
    out
}

fn version_numbers(text: &str) -> Vec<u64> {
    text.split(|c: char| !c.is_ascii_digit()).filter_map(|part| part.parse().ok()).collect()
}

/// Drops one client's cached scan, its stored versions and the Store answer.
pub fn forget_client(id: &str) {
    let paths: Vec<PathBuf> = SCANS.lock().ok().and_then(|guard| {
        let scan = guard.as_ref().and_then(|(_, scans)| scans.get(id))?;
        Some(scan.candidates.iter().map(|candidate| PathBuf::from(&candidate.path)).collect())
    }).unwrap_or_default();
    super::installation::forget_versions(paths);
    super::install_store_windows::forget_store();
    if let Ok(mut guard) = SCANS.lock() {
        if let Some((_, scans)) = guard.as_mut() {
            scans.remove(id);
        }
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default()
}

fn windows_apps() -> Option<PathBuf> {
    root_path(Root::Local, home_dir().as_deref()).map(|local| local.join("Microsoft\\WindowsApps"))
}

fn root_path(root: Root, home: Option<&Path>) -> Option<PathBuf> {
    match root {
        Root::Local => std::env::var_os("LOCALAPPDATA").map(PathBuf::from).or_else(|| home.map(|home| home.join("AppData\\Local"))),
        Root::Home => home.map(Path::to_path_buf),
    }
}
