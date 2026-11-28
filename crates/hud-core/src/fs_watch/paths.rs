//! Path-mapping helpers shared by the watcher and its tests.
use crate::agents::types::FileCursor;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub fn owning_root<'a>(path: &Path, roots: &'a [PathBuf]) -> Option<&'a Path> {
    roots
        .iter()
        .find(|root| path.starts_with(root) || root.starts_with(path))
        .map(PathBuf::as_path)
}

/// Drops roots that are contained in (or equal to) another root, so nested dirs are
/// never watched twice. Comparison uses canonicalized keys; parents sort first.
pub fn dedup_roots(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut candidates: Vec<(PathBuf, PathBuf)> = Vec::new(); // (root, canonical key)
    for root in roots {
        if root.as_os_str().is_empty() {
            continue;
        }
        let key = canonical_key(&root);
        candidates.push((root, key));
    }
    candidates.sort_by_key(|(_, key)| key.as_os_str().len());
    let mut kept: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (root, key) in candidates {
        if kept.iter().any(|(_, kept_key)| key.starts_with(kept_key)) {
            continue;
        }
        kept.push((root, key));
    }
    kept.into_iter().map(|(root, _)| root).collect()
}

pub fn canonical_key(path: &Path) -> PathBuf {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
}

/// True when a file's current `(len, modified)` stat differs from the stored cursor.
/// Used by the collector's stat-only "look" to catch writes that fs events miss
/// (long-lived file handles holding an open append fd are invisible to RDCH).
pub fn stat_differs(cursor: &FileCursor, meta: &std::fs::Metadata) -> bool {
    if meta.len() != cursor.file_size {
        return true;
    }
    if let Ok(modified) = meta.modified() {
        if let Ok(elapsed) = modified.duration_since(UNIX_EPOCH) {
            return elapsed.as_millis() as i64 != cursor.modified_ms;
        }
    }
    false
}
