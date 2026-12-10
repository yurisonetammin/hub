//! Where Antigravity's programs are on this computer, and which of them is
//! the command line.
//!
//! `agy.exe` (the CLI) and the IDE's launcher (`agy.cmd`, which opens the
//! IDE) go by the same name and are told apart here, and are reported
//! apart: a launcher found first must never hide the command line, and a
//! machine with only the launcher has no command line at all.
//!
//! Nothing here runs a server. What it says of a version comes from
//! `agy --version`, which on a machine without the program is never read.
use crate::agents::types::ScanContext;
use std::path::{Path, PathBuf};

/// The file names looked for, in the order they are looked for in a folder.
const NAMES: [&str; 4] = ["agy.exe", "agy.cmd", "agy.bat", "antigravity.exe"];

/// What a program found is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// `agy.exe`: the command line, whose `acp` subcommand is the server.
    CommandLine,
    /// `agy.cmd` / `agy.bat`: the desktop IDE's launcher, which opens the
    /// IDE. Never driven.
    IdeLauncher,
    /// `antigravity.exe`: the desktop app.
    Desktop,
    Unknown,
}

/// Where a program was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The path the person set.
    Manual,
    /// A process running now.
    RunningProcess,
    /// A folder on `PATH`.
    Path,
    /// `%LOCALAPPDATA%\Programs\Antigravity\bin`.
    LocalPrograms,
    /// `%ProgramFiles%\Antigravity\bin`.
    ProgramFiles,
    /// `~/.local/bin`.
    UserBin,
    /// `~/.gemini/antigravity-cli/bin`.
    GeminiCliBin,
}

/// One program found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub kind: EntryKind,
    pub source: Source,
    /// What `agy --version` said, where it could be read.
    pub version: Option<String>,
}

/// What this computer offers the probe.
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub manual: Option<PathBuf>,
    /// Executables of the Antigravity processes running now.
    pub running: Vec<PathBuf>,
    pub path_dirs: Vec<PathBuf>,
    pub homes: Vec<PathBuf>,
    pub local_appdata: Option<PathBuf>,
    pub program_files: Option<PathBuf>,
}

impl Env {
    /// This computer's environment, with the homes and AppData of `ctx`.
    pub fn from_scan(ctx: &ScanContext) -> Self {
        Self {
            manual: None,
            running: super::super::os_probe::discover_processes()
                .into_iter()
                .map(|process| PathBuf::from(process.executable))
                .collect(),
            path_dirs: std::env::var_os("PATH")
                .map(|paths| std::env::split_paths(&paths).collect())
                .unwrap_or_default(),
            homes: ctx.homes.clone(),
            local_appdata: ctx.local_appdata.clone(),
            program_files: std::env::var_os("ProgramFiles").map(PathBuf::from),
        }
    }
}

/// What was found, and where it was looked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub entries: Vec<Entry>,
    /// Every folder and file that was looked at.
    pub checked: Vec<PathBuf>,
    /// The command line, where there is one.
    pub command_line: Option<Entry>,
    /// The IDE's launcher, where there is one. Reported apart.
    pub ide_launcher: Option<Entry>,
}

/// Whether the program at `path` is the command line, from its name and its
/// first bytes.
pub fn kind_of(path: &Path) -> EntryKind {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match name.as_str() {
        "agy.cmd" | "agy.bat" => EntryKind::IdeLauncher,
        "antigravity.exe" => EntryKind::Desktop,
        "agy.exe" => match head(path) {
            Some(bytes) if !bytes.starts_with(b"MZ") => EntryKind::Unknown,
            _ => EntryKind::CommandLine,
        },
        _ => EntryKind::Unknown,
    }
}

/// The first bytes of a file, where it can be read.
fn head(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut bytes = [0u8; 2];
    let read = file.read(&mut bytes).ok()?;
    (read == 2).then(|| bytes.to_vec())
}

/// Looks for Antigravity's programs. `version_of` reads a program's version;
/// [`read_version`] is this computer's.
pub fn probe(env: &Env, version_of: &dyn Fn(&Path) -> Option<String>) -> Report {
    let mut report = Report::default();
    let mut seen: Vec<String> = Vec::new();
    let look = |report: &mut Report, seen: &mut Vec<String>, path: PathBuf, source: Source| {
        report.checked.push(path.clone());
        if !path.is_file() {
            return;
        }
        let key = path.to_string_lossy().to_ascii_lowercase();
        if seen.contains(&key) {
            return;
        }
        seen.push(key);
        let kind = kind_of(&path);
        let version = (kind == EntryKind::CommandLine)
            .then(|| version_of(&path))
            .flatten();
        report.entries.push(Entry { path, kind, source, version });
    };
    if let Some(manual) = env.manual.clone() {
        look(&mut report, &mut seen, manual, Source::Manual);
    }
    for running in &env.running {
        look(&mut report, &mut seen, running.clone(), Source::RunningProcess);
    }
    let mut folders: Vec<(PathBuf, Source)> = Vec::new();
    for home in &env.homes {
        folders.push((home.join(".local").join("bin"), Source::UserBin));
        folders.push((
            home.join(".gemini").join("antigravity-cli").join("bin"),
            Source::GeminiCliBin,
        ));
    }
    if let Some(local) = &env.local_appdata {
        for name in ["Antigravity", "antigravity"] {
            folders.push((local.join("Programs").join(name).join("bin"), Source::LocalPrograms));
        }
    }
    if let Some(program_files) = &env.program_files {
        folders.push((program_files.join("Antigravity").join("bin"), Source::ProgramFiles));
    }
    for dir in &env.path_dirs {
        folders.push((dir.clone(), Source::Path));
    }
    for (folder, source) in folders {
        report.checked.push(folder.clone());
        for name in NAMES {
            look(&mut report, &mut seen, folder.join(name), source);
        }
    }
    report.command_line = report
        .entries
        .iter()
        .find(|entry| entry.kind == EntryKind::CommandLine)
        .cloned();
    report.ide_launcher = report
        .entries
        .iter()
        .find(|entry| entry.kind == EntryKind::IdeLauncher)
        .cloned();
    report
}

mod state;
mod version;

pub use state::{reason, state, Facts, SignIn, State};
pub use version::{read_version, version_in};

#[cfg(test)]
#[path = "probe_tests.rs"]
mod tests;
