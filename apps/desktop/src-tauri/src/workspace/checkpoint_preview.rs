//! Read-only restore preview. Writing back requires the same digest and a backup.

use super::checkpoint::snapshot;
use super::git::{git, git_env};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Clone, Serialize)]
pub(crate) struct Report {
    pub root: String,
    pub reference: String,
    pub baseline: String,
    pub digest: String,
    pub impact: Vec<String>,
    pub conflicts: Vec<String>,
    pub renames: Vec<(String, String)>,
}

pub(crate) fn inspect(root: &Path, reference: &str) -> Result<Report, String> {
    if reference.contains('\0') || reference.split_whitespace().count() != 1 {
        return Err("The checkpoint reference is not a single git revision.".into());
    }
    let revision = git(root, &["rev-parse", "--verify", "--end-of-options", &format!("{reference}^{{commit}}")])?;
    let revision = revision.trim();
    let head = git(root, &["rev-parse", "HEAD"])?;
    let status_raw = git(root, &["status", "--porcelain", "-z", "--untracked-files=all"])?;
    let diff_raw = git(root, &["diff", "-M", "--name-status", "-z", revision])?;
    let entries = parse_status_z(&status_raw)?;
    let mut impact = Vec::new();
    let mut conflicts = Vec::new();
    for entry in &entries {
        if entry.code.contains('U') || entry.code == "AA" || entry.code == "DD" {
            conflicts.push(format!("{} {}", entry.code, entry.path));
        }
    }
    let mut renames = Vec::new();
    for (relative, original) in parse_diff_z(&diff_raw)? {
        if let Some(old) = original {
            if !safe_path(root, &old) || !safe_path(root, &relative)
                || root.join(&old).try_exists().unwrap_or(true)
                || !root.join(&relative).is_file()
                || git(root, &["rev-parse", &format!(":{relative}")]).is_err() {
                conflicts.push(format!("Cannot safely move {relative} → {old}"));
                continue;
            }
            renames.push((relative.clone(), old));
        } else if git(root, &["cat-file", "-e", &format!("{revision}:{relative}")]).is_err() {
            conflicts.push(format!("No checkpoint version for {relative}"));
            continue;
        }
        if !safe_path(root, &relative) {
            conflicts.push(format!("outside {relative}"));
            continue;
        }
        let path = root.join(&relative);
        if path.symlink_metadata().is_ok_and(|meta| meta.file_type().is_symlink()) {
            conflicts.push(format!("symlink {relative}"));
            continue;
        }
        impact.push(relative);
    }
    let content = content_stamp(root, &entries, &impact)?;
    let porcelain = entries.iter().map(|entry| format!("{} {}", entry.code, entry.path)).collect::<Vec<_>>().join("\n");
    let baseline = format!("{head}\n{revision}\n{porcelain}\n{content}");
    let digest = digest_of(&baseline, reference, &impact, &conflicts);
    Ok(Report {
        root: root.display().to_string(),
        renames,
        reference: revision.to_owned(),
        baseline,
        digest,
        impact,
        conflicts,
    })
}

pub(crate) fn apply(root: &Path, reference: &str, preview: &str, baseline: &str) -> Result<(), String> {
    let report = inspect(root, reference)?;
    if report.digest != preview || report.baseline != baseline {
        return Err("The worktree changed after the preview. Restore was not written.".into());
    }
    if !report.conflicts.is_empty() {
        return Err("Restore stopped because the preview has conflicts.".into());
    }
    let targets: Vec<_> = report.impact.iter().map(|path| report.renames.iter()
        .find(|(current, _)| current == path).map(|(_, old)| old).unwrap_or(path).clone()).collect();
    rehearse(root, &report.reference, &targets)?;
    let backup = snapshot(root, "before-restore", chrono::Utc::now().timestamp_millis().max(1) as u64)?;
    if backup.is_empty() {
        return Err("The restore backup was not created.".into());
    }
    if inspect(root, reference)?.digest != preview {
        return Err("The worktree changed during backup. Preview again.".into());
    }
    let source = format!("--source={}", report.reference);
    for (current, original) in &report.renames {
        if !safe_path(root, original) || !safe_path(root, current) || root.join(original).try_exists().unwrap_or(true) {
            return Err(format!("Refusing to replace {original}"));
        }
        if let Some(parent) = root.join(original).parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        git(root, &["--literal-pathspecs", "mv", "--", current, original])?;
    }
    for path in targets {
        if !safe_path(root, &path) { return Err(format!("Refusing to write {path}")); }
        // Refresh the index stat cache when the target already matches the index.
        // On Windows the checkout can change LF to CRLF without changing the blob.
        let target = git(root, &["rev-parse", &format!("{}:{path}", report.reference)])?;
        if git(root, &["rev-parse", &format!(":{path}")]).is_ok_and(|index| index == target) {
            git(root, &["--literal-pathspecs", "checkout-index", "-f", "-u", "--", &path])?;
        } else {
            git(root, &["--literal-pathspecs", "restore", &source, "--worktree", "--", &path])?;
        }
    }
    Ok(())
}

fn safe_path(root: &Path, relative: &str) -> bool {
    if !contained(root, relative) { return false; }
    let mut path = root.to_path_buf();
    for part in Path::new(relative) {
        path.push(part);
        match path.symlink_metadata() {
            Ok(meta) if meta.file_type().is_symlink() => return false,
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return false,
            _ => {}
        }
    }
    true
}

fn contained(root: &Path, relative: &str) -> bool {
    if relative.is_empty() || relative.contains('\0') { return false; }
    if relative.split(['/', '\\']).any(|part| part.is_empty() || part == "." || part == "..") { return false; }
    root.join(relative).starts_with(root)
}

struct StatusEntry { code: String, path: String }

fn content_stamp(root: &Path, entries: &[StatusEntry], impact: &[String]) -> Result<String, String> {
    let mut names: Vec<String> = entries.iter().map(|entry| entry.path.clone()).collect();
    for path in impact {
        if !names.iter().any(|item| item == path) { names.push(path.clone()); }
    }
    names.sort();
    names.dedup();
    let mut hasher = Sha256::new();
    for relative in &names {
        hasher.update(relative.as_bytes());
        let code = entries.iter().find(|entry| entry.path == *relative).map(|entry| entry.code.as_str()).unwrap_or(" M");
        let worktree = code.chars().nth(1).unwrap_or(' ');
        if !safe_path(root, relative) { return Err(format!("Unsafe path {relative}")); }
        if root.join(relative).is_dir() {
            hasher.update(b"dir");
        } else if worktree == 'D' {
            hasher.update(b"");
        } else {
            match std::fs::read(root.join(relative)) {
                Ok(bytes) => hasher.update(&bytes),
                Err(error) => return Err(format!("Could not read {relative}: {error}")),
            }
        }
        let index_side = code.chars().next().unwrap_or(' ');
        match git(root, &["rev-parse", &format!(":{relative}")]) {
            Ok(value) => hasher.update(value.trim().as_bytes()),
            Err(_) if index_side == '?' => hasher.update(b""),
            Err(error) => return Err(format!("Could not read the index for {relative}: {error}")),
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn parse_status_z(raw: &str) -> Result<Vec<StatusEntry>, String> {
    let parts: Vec<&str> = raw.split('\0').filter(|part| !part.is_empty()).collect();
    let mut index = 0;
    let mut entries = Vec::new();
    while index < parts.len() {
        let head = parts[index];
        if head.len() < 3 { return Err("Git status record is incomplete.".into()); }
        let code = head[..2].to_owned();
        let first = head[3..].to_owned();
        if code.chars().any(|mark| mark == 'R' || mark == 'C') {
            let _original = parts.get(index + 1).ok_or("A Git rename record is incomplete.")?;
            entries.push(StatusEntry { code, path: first });
            index += 2;
        } else {
            entries.push(StatusEntry { code, path: first });
            index += 1;
        }
    }
    Ok(entries)
}

fn parse_diff_z(raw: &str) -> Result<Vec<(String, Option<String>)>, String> {
    let parts: Vec<&str> = raw.split('\0').filter(|part| !part.is_empty()).collect();
    let mut index = 0;
    let mut paths = Vec::new();
    while index < parts.len() {
        let code = parts[index];
        if code.starts_with('R') || code.starts_with('C') {
            let path = parts.get(index + 2).ok_or("A Git rename record is incomplete.")?.to_string();
            let original = code.starts_with('R').then(|| parts[index + 1].to_owned());
            paths.push((path, original));
            index += 3;
        } else {
            let path = parts.get(index + 1).ok_or("A Git path record is incomplete.")?.to_string();
            paths.push((path, None));
            index += 2;
        }
    }
    Ok(paths)
}

fn rehearse(root: &Path, reference: &str, impact: &[String]) -> Result<(), String> {
    let scratch = std::env::temp_dir().join(format!("hud-rehearse-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&scratch).map_err(|error| error.to_string())?;
    let result = (|| {
        let temporary = scratch.join("index");
        let work = scratch.join("work");
        std::fs::create_dir(&work).map_err(|e| e.to_string())?;
        let index = temporary.to_str().ok_or("Invalid temporary path")?;
        let dest = work.to_str().ok_or("Invalid temporary worktree")?;
        let env = [("GIT_INDEX_FILE", index), ("GIT_WORK_TREE", dest)];
        git_env(root, &["read-tree", reference], &env)?;
        for relative in impact {
            if !safe_path(root, relative) { return Err(format!("Refusing to write {relative}.")); }
            let mode = git(root, &["--literal-pathspecs", "ls-tree", reference, "--", relative])?;
            if !mode.starts_with("100") { return Err(format!("Not a regular file: {relative}")); }
            git_env(root, &["--literal-pathspecs", "checkout-index", "--", relative], &env)?;
            if !work.join(relative).is_file() { return Err(format!("Could not rehearse {relative}")); }
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(scratch);
    result
}

fn digest_of(baseline: &str, reference: &str, impact: &[String], conflicts: &[String]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(baseline.as_bytes());
    hasher.update(reference.as_bytes());
    for item in impact { hasher.update(item.as_bytes()); }
    for item in conflicts { hasher.update(item.as_bytes()); }
    format!("{:x}", hasher.finalize())
}
