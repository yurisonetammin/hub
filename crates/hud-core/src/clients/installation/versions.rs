//! The version a program printed last, kept while its file stays the same.
//! Asking never blocks: a missing or stale answer is re-probed on a worker
//! thread and stays `None` until that answers.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

#[cfg(windows)]
use super::super::install_windows as install_impl;
#[cfg(not(windows))]
use super::super::install_stub as install_impl;

const VERSION_TTL: Duration = Duration::from_secs(300);
const PROBE_THROTTLE: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
struct VersionEntry {
    at: Instant,
    stamp: Option<(u64, Option<SystemTime>)>,
    version: Option<String>,
    requested: Instant,
}

static VERSIONS: LazyLock<Mutex<HashMap<PathBuf, VersionEntry>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn cached_version(path: &Path) -> Option<String> {
    let stamp = file_stamp(path);
    let Ok(mut versions) = VERSIONS.lock() else { return None };
    let now = Instant::now();
    let entry = versions.entry(path.to_path_buf()).or_insert(VersionEntry { at: now, stamp, version: None, requested: now });
    let fresh = entry.stamp.is_some() && entry.stamp == stamp && entry.at.elapsed() < VERSION_TTL;
    if !fresh && entry.requested.elapsed() >= PROBE_THROTTLE {
        entry.requested = now;
        let path = path.to_path_buf();
        let _ = std::thread::Builder::new().name("hud-version-probe".into()).spawn(move || {
            super::probe_begin();
            let version = install_impl::probe_version(&path);
            let stamp = file_stamp(&path);
            if let Ok(mut versions) = VERSIONS.lock() {
                if let Some(entry) = versions.get_mut(&path) {
                    entry.at = Instant::now();
                    entry.stamp = stamp;
                    entry.version = version;
                }
            }
            super::probe_end();
        });
    }
    entry.version.clone()
}

/// Stores a version asked for on the caller's thread (an explicit refresh).
pub fn store_version(path: &Path, version: Option<String>) {
    if let Ok(mut versions) = VERSIONS.lock() {
        let now = Instant::now();
        versions.insert(path.to_path_buf(), VersionEntry { at: now, stamp: file_stamp(path), version, requested: now });
    }
}

pub fn forget_versions(paths: impl IntoIterator<Item = PathBuf>) {
    if let Ok(mut versions) = VERSIONS.lock() {
        for path in paths {
            versions.remove(&path);
        }
    }
}

fn file_stamp(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// The version word in what a program printed: the first word of its first
/// line that reads as one (`2.1.335 (Claude Code)`, `codex-cli 0.173.0`).
pub fn version_in(printed: &str) -> Option<String> {
    let line = printed.lines().find(|line| !line.trim().is_empty())?;
    line.split_whitespace()
        .map(|word| word.trim_start_matches('v').trim_end_matches([',', ';']))
        .find(|word| {
            word.starts_with(|c: char| c.is_ascii_digit())
                && word.contains('.')
                && word.len() <= 64
                && word.chars().all(|c| c.is_ascii_alphanumeric() || ".-+_".contains(c))
        })
        .map(str::to_owned)
}
