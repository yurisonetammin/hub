//! One client's program on this computer: every candidate path with where it
//! came from, the selected path, the version and why the client cannot be
//! used. One answer for settings, the composer data and `list_sessions`.
//! The scan is host-specific (`install_windows` / `install_stub`); the
//! selection here is pure, so tests inject their own candidates.
use super::catalog::{by_id, ClientDef, F_LAUNCH};
use super::discover::{current_facts, presence_for, HostFacts};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[cfg(windows)]
use super::install_windows as install_impl;
#[cfg(not(windows))]
use super::install_stub as install_impl;

mod capabilities;
mod findings;
mod saved;
mod versions;

pub use capabilities::{capabilities, Capability};
pub use findings::{
    custom_note, evidence, find, programs, with_session_findings, Finding, Programs, ITEM_INSTALLED, ITEM_OPEN,
    ITEM_REACHABLE, ITEM_SEND, ITEM_START, ITEM_STOP,
};
pub use saved::{
    forget as forget_saved_paths, publish as publish_program_paths,
    publish_config as publish_program_paths_from_config, saved as saved_program_path,
};
pub use versions::{cached_version, forget_versions, store_version, version_in};

/// How many background probes are still running: the host facts, the program
/// scan and the version asks. A card build answers from the last probe and
/// reports this, so the interface can show that it is still refreshing
/// instead of waiting for the host.
static PROBES: std::sync::Mutex<u32> = std::sync::Mutex::new(0);

pub fn probe_begin() {
    if let Ok(mut count) = PROBES.lock() {
        *count = count.saturating_add(1);
    }
}

pub fn probe_end() {
    if let Ok(mut count) = PROBES.lock() {
        *count = count.saturating_sub(1);
    }
}

pub fn probes_running() -> bool {
    PROBES.lock().map(|count| *count > 0).unwrap_or(false)
}

pub const SRC_CUSTOM: &str = "custom";
/// Where a found path came from: a folder on `PATH`, an installer's known
/// folder, the copy a desktop app or the Store package carries, an editor
/// extension's copy, a running process or a Start Menu shortcut.
pub const SRC_PATH: &str = "path";
pub const SRC_FOLDER: &str = "folder";
pub const SRC_APP: &str = "app";
pub const SRC_STORE: &str = "store";
pub const SRC_EXTENSION: &str = "extension";
pub const SRC_PROCESS: &str = "process";
pub const SRC_SHORTCUT: &str = "shortcut";

#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    pub path: String,
    pub source: &'static str,
    pub usable: bool,
    /// Why this copy is not usable (`missing`, `folder`, `not_absolute`).
    pub reason: Option<&'static str>,
}

/// What the host scan found for one client, before the person's own path
/// is applied. Candidate order is the selection priority.
#[derive(Clone, Debug, Default)]
pub struct Scan {
    pub candidates: Vec<Candidate>,
    /// Every location the scan looked at, so "not found" stands on something.
    pub probed: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Installation {
    pub client_id: String,
    /// `desktop` / `cli` / `ide`, `unknown` when the catalog does not say.
    pub kind: &'static str,
    /// The evidence state (`open` / `installed` / `not_installed` / `unknown`),
    /// separate from whether a program path was found.
    pub presence: String,
    pub installed: bool,
    pub selected: Option<String>,
    pub selected_source: Option<&'static str>,
    /// `custom_path` when the person's path won, `auto_priority` otherwise.
    pub selected_reason: Option<&'static str>,
    /// The program's own `--version` word; `None` stays unknown and never
    /// means "not installed".
    pub version: Option<String>,
    pub candidates: Vec<Candidate>,
    pub probed: Vec<String>,
    pub custom_path: Option<String>,
    /// Why the person's own path is not usable right now.
    pub custom_problem: Option<&'static str>,
    /// Why the client cannot be used at all.
    pub unusable_reason: Option<&'static str>,
    /// The program that opens the client itself. Opening a client says
    /// nothing about whether Agent HUD can drive a session in it.
    pub open_program: Option<String>,
    pub open_reason: Option<&'static str>,
    /// The program Agent HUD starts a session with; only a command-line
    /// client has one.
    pub start_program: Option<String>,
    pub start_reason: Option<&'static str>,
    /// `installed`, `open` and `start`, each with its own evidence.
    pub findings: Vec<Finding>,
}

/// Combines the host scan with the person's own path into one answer. A set
/// path that is absolute and exists is the one used; a set path that no
/// longer resolves is reported and the automatic order decides again, so a
/// stale path never pins the client.
pub fn resolve(client: &ClientDef, custom: Option<&str>, scan: &Scan, facts: &HostFacts) -> Installation {
    let presence = presence_for(client, facts, &[]);
    let cleaned = custom.map(clean_path);
    let custom_problem = cleaned.as_deref().and_then(|raw| custom_path_problem(Path::new(raw)));
    let mut candidates = Vec::new();
    let mut selected: Option<Candidate> = None;
    match (cleaned.as_deref(), custom_problem) {
        (Some(raw), None) => {
            let picked = Candidate { path: raw.to_string(), source: SRC_CUSTOM, usable: true, reason: None };
            selected = Some(picked.clone());
            candidates.push(picked);
        }
        (Some(raw), Some(reason)) => candidates.push(Candidate { path: raw.to_string(), source: SRC_CUSTOM, usable: false, reason: Some(reason) }),
        _ => {}
    }
    for candidate in &scan.candidates {
        if selected.as_ref().is_some_and(|picked| picked.path.eq_ignore_ascii_case(&candidate.path)) {
            continue;
        }
        if selected.is_none() && candidate.usable {
            selected = Some(candidate.clone());
        }
        candidates.push(candidate.clone());
    }
    let usable = candidates.iter().any(|candidate| candidate.usable);
    let installed = usable || matches!(presence.state, "open" | "installed");
    let custom_won = selected.as_ref().is_some_and(|picked| picked.source == SRC_CUSTOM);
    let version = selected.as_ref().and_then(|picked| cached_version(Path::new(&picked.path)));
    let kind = client_kind(client);
    let unusable_reason = if installed { None } else if presence.state == "unknown" { Some("unknown") } else { Some("not_installed") };
    let picked = programs(kind, client.flags & F_LAUNCH != 0, installed, unusable_reason, selected.as_ref());
    Installation {
        client_id: client.id.to_string(),
        kind,
        presence: presence.state.to_string(),
        installed,
        selected: selected.as_ref().map(|picked| picked.path.clone()),
        selected_source: selected.as_ref().map(|picked| picked.source),
        selected_reason: if custom_won { Some("custom_path") } else if selected.is_some() { Some("auto_priority") } else { None },
        version,
        candidates,
        probed: scan.probed.clone(),
        custom_path: custom.map(str::to_string),
        custom_problem,
        unusable_reason,
        open_program: picked.open.clone(),
        open_reason: picked.open_reason,
        start_program: picked.start.clone(),
        start_reason: picked.start_reason,
        findings: evidence(presence.state, installed, unusable_reason, selected.as_ref(), &picked, scan, custom_problem),
    }
}

/// Whether a path the person set can be used: absolute, present, a file.
pub fn custom_path_problem(path: &Path) -> Option<&'static str> {
    if !path.is_absolute() {
        Some("not_absolute")
    } else if !path.exists() {
        Some("missing")
    } else if !path.is_file() {
        Some("folder")
    } else {
        None
    }
}

fn clean_path(raw: &str) -> String {
    raw.trim().trim_matches('"').to_string()
}

pub fn client_kind(client: &ClientDef) -> &'static str {
    if client.surface == "desktop" || client.id.ends_with("-desktop") || client.id.ends_with("_desktop") || client.label.contains("Desktop") {
        "desktop"
    } else if client.surface == "ide" || client.id.ends_with("-ide") {
        "ide"
    } else if client.surface == "cli" || client.id.ends_with("-cli") || client.label.contains("CLI") {
        "cli"
    } else {
        "unknown"
    }
}

pub fn install_for(client: &ClientDef, custom: Option<&str>, facts: &HostFacts) -> Installation {
    let scan = install_impl::scan_client(client);
    resolve(client, custom, &scan, facts)
}

/// The same answer without waiting for the host: whatever the last probe
/// left behind, with a worker asked to look again. The settings page uses
/// this so the cards appear first and the probes finish behind them.
pub fn install_for_cached(client: &ClientDef, custom: Option<&str>, facts: &HostFacts) -> Installation {
    let scan = install_impl::scan_client_cached(client);
    resolve(client, custom, &scan, facts)
}

fn blank(client_id: &str, custom: Option<&str>) -> Installation {
    Installation {
        client_id: client_id.to_string(),
        kind: "unknown",
        presence: "unknown".into(),
        installed: false,
        selected: None,
        selected_source: None,
        selected_reason: None,
        version: None,
        candidates: Vec::new(),
        probed: Vec::new(),
        custom_path: custom.map(str::to_string),
        custom_problem: None,
        unusable_reason: Some("unknown"),
        open_program: None,
        open_reason: Some("unknown"),
        start_program: None,
        start_reason: Some("unknown"),
        findings: vec![Finding::unknown(ITEM_INSTALLED, "unknown", vec!["client is not in the catalog".into()])],
    }
}

/// The person's saved path for one client, applied to an explicit one: an
/// explicit argument wins, and a caller that has no configuration of its own
/// still selects the program the settings page shows.
fn effective(custom: Option<&str>, client_id: &str) -> Option<String> {
    custom.map(str::to_string).or_else(|| saved_program_path(client_id))
}

/// The one answer for `client_id`, with the person's own path applied.
pub fn installation(client_id: &str, custom: Option<&str>) -> Installation {
    let custom = effective(custom, client_id);
    match by_id(client_id) {
        Some(client) => install_for(&client, custom.as_deref(), &current_facts()),
        None => blank(client_id, custom.as_deref()),
    }
}

/// The same answer from the last probe, never waiting for the host.
pub fn installation_cached(client_id: &str, custom: Option<&str>) -> Installation {
    let custom = effective(custom, client_id);
    match by_id(client_id) {
        Some(client) => install_for_cached(&client, custom.as_deref(), &super::discover::cached_facts()),
        None => blank(client_id, custom.as_deref()),
    }
}

/// The program to run for `client_id`; whoever starts or sends takes this.
pub fn selected_program(client_id: &str, custom: Option<&str>) -> Option<PathBuf> {
    installation(client_id, custom).selected.map(PathBuf::from)
}

/// The program that opens the client itself.
pub fn open_program(client_id: &str, custom: Option<&str>) -> Option<PathBuf> {
    installation(client_id, custom).open_program.map(PathBuf::from)
}

/// The program Agent HUD starts a session with; `None` for a client that can
/// only be opened.
pub fn start_program(client_id: &str, custom: Option<&str>) -> Option<PathBuf> {
    installation(client_id, custom).start_program.map(PathBuf::from)
}

/// The program a real run takes: the unified answer, and when the last probe
/// had not finished yet, one synchronous re-probe before giving up. Only a
/// caller that is about to run something uses this; nothing that merely
/// reports state waits for the host.
pub fn run_program(client_id: &str, custom: Option<&str>) -> Option<PathBuf> {
    let custom = effective(custom, client_id);
    match installation(client_id, custom.as_deref()).selected {
        Some(path) => Some(PathBuf::from(path)),
        None => refresh_installation(client_id, custom.as_deref()).selected.map(PathBuf::from),
    }
}

/// Re-probes one client: drops its cached scan, its versions and the Store
/// answer, then rescans and asks the selected program for its version.
pub fn refresh_installation(client_id: &str, custom: Option<&str>) -> Installation {
    let Some(client) = by_id(client_id) else { return installation(client_id, custom) };
    let custom = effective(custom, client_id);
    super::discover::forget_facts();
    install_impl::forget_client(client_id);
    let facts = current_facts();
    let scan = install_impl::scan_client_sync(&client);
    let mut install = resolve(&client, custom.as_deref(), &scan, &facts);
    if let Some(path) = install.selected.clone() {
        let version = install_impl::probe_version(Path::new(&path));
        store_version(Path::new(&path), version.clone());
        install.version = version;
    }
    install
}

#[cfg(test)]
mod tests;
