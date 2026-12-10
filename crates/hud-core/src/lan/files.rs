//! Which files a paired browser may open, and how a path that is not on the
//! list is refused without touching it.
//!
//! Two gates run in order. A lexical gate folds `.` and `..` in the requested
//! text and rejects anything that is not plainly inside an allowed root, so a
//! traversal is answered without reading the disk at all. A second gate runs
//! on the canonical path — symlinks and junctions resolved — and compares it
//! exactly against the canonical roots, so a link planted inside an allowed
//! folder cannot lead out of it.

use std::path::{Component, Path, PathBuf};

pub const DEFAULT_TEXT_LIMIT: u64 = 256 * 1024;
pub const DEFAULT_MEDIA_LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Text,
    Image,
    Audio,
    Video,
    Other,
}

impl MediaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            MediaKind::Text => "text",
            MediaKind::Image => "image",
            MediaKind::Audio => "audio",
            MediaKind::Video => "video",
            MediaKind::Other => "other",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileError {
    /// Not an absolute path, or it carries a NUL byte.
    Malformed,
    /// Not inside any allowed root. Answered without reading the disk.
    OutsideRoots,
    /// Inside an allowed root, but nothing is there.
    Missing,
    /// Inside an allowed root, but it is a directory or a device.
    NotAFile,
    /// Bigger than the limit for its kind.
    TooLarge { limit: u64 },
    Unreadable,
}

impl FileError {
    pub fn status(&self) -> u16 {
        match self {
            FileError::Malformed | FileError::OutsideRoots => 403,
            FileError::Missing => 404,
            FileError::NotAFile => 403,
            FileError::TooLarge { .. } => 413,
            FileError::Unreadable => 500,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            FileError::Malformed => "path_malformed",
            FileError::OutsideRoots => "path_not_allowed",
            FileError::Missing => "path_missing",
            FileError::NotAFile => "path_not_a_file",
            FileError::TooLarge { .. } => "path_too_large",
            FileError::Unreadable => "path_unreadable",
        }
    }
}

#[derive(Clone, Debug)]
pub struct FilePreview {
    pub path: String,
    pub kind: MediaKind,
    pub mime: &'static str,
    pub bytes: Vec<u8>,
    pub size: u64,
    pub truncated: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FilePolicy {
    roots: Vec<PathBuf>,
    text_limit: u64,
    media_limit: u64,
}

impl FilePolicy {
    /// Roots that cannot be resolved are dropped: a root that does not exist
    /// now must not be allowed to match a path later.
    pub fn new<I, P>(roots: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        let roots = roots
            .into_iter()
            .filter_map(|root| std::fs::canonicalize(root.as_ref()).ok())
            .collect::<Vec<_>>();
        Self { roots, text_limit: DEFAULT_TEXT_LIMIT, media_limit: DEFAULT_MEDIA_LIMIT }
    }

    pub fn with_limits(mut self, text_limit: u64, media_limit: u64) -> Self {
        self.text_limit = text_limit;
        self.media_limit = media_limit;
        self
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// The gate a path has to pass before any byte of it is read.
    pub fn authorize(&self, requested: &str) -> Result<PathBuf, FileError> {
        if requested.is_empty() || requested.contains('\0') {
            return Err(FileError::Malformed);
        }
        let raw = Path::new(requested);
        if !raw.is_absolute() {
            return Err(FileError::Malformed);
        }
        // Gate one: fold the text and refuse anything not plainly inside a
        // root. Nothing on disk has been touched when this answers.
        let folded = fold(raw).ok_or(FileError::OutsideRoots)?;
        if !self.roots.iter().any(|root| maybe_covers(root, &folded)) {
            return Err(FileError::OutsideRoots);
        }
        // Gate two: resolve links, then compare exactly.
        let canonical = std::fs::canonicalize(raw).map_err(|_| FileError::Missing)?;
        if !self.roots.iter().any(|root| canonical.starts_with(root)) {
            return Err(FileError::OutsideRoots);
        }
        let meta = std::fs::metadata(&canonical).map_err(|_| FileError::Missing)?;
        if !meta.is_file() {
            return Err(FileError::NotAFile);
        }
        Ok(canonical)
    }

    pub fn read(&self, requested: &str) -> Result<FilePreview, FileError> {
        let canonical = self.authorize(requested)?;
        let kind = media_kind(&canonical);
        let size = std::fs::metadata(&canonical).map_err(|_| FileError::Missing)?.len();
        let limit = if kind == MediaKind::Text { self.text_limit } else { self.media_limit };
        if size > limit && kind != MediaKind::Text {
            return Err(FileError::TooLarge { limit });
        }
        let bytes = std::fs::read(&canonical).map_err(|_| FileError::Unreadable)?;
        let truncated = bytes.len() as u64 > limit;
        let bytes = if truncated { truncate_text(&bytes, limit as usize) } else { bytes };
        Ok(FilePreview {
            path: canonical.to_string_lossy().into_owned(),
            kind,
            mime: mime_for(&canonical),
            bytes,
            size,
            truncated,
        })
    }
}

/// Folds `.` and `..` without touching the disk. `None` means the path walks
/// up past its own root, which no request may do.
fn fold(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    let mut depth = 0usize;
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
                out.pop();
            }
            Component::Normal(name) => {
                depth += 1;
                out.push(name);
            }
        }
    }
    Some(out)
}

/// Exact containment, component by component.
fn maybe_covers(root: &Path, candidate: &Path) -> bool {
    let mut left = root.components();
    let mut right = candidate.components();
    loop {
        match (left.next(), right.next()) {
            (None, _) => return true,
            (Some(_), None) => return false,
            (Some(a), Some(b)) => {
                if !a.as_os_str().eq(b.as_os_str()) && !a.as_os_str().to_string_lossy().eq_ignore_ascii_case(&b.as_os_str().to_string_lossy()) {
                    return false;
                }
            }
        }
    }
}

fn truncate_text(bytes: &[u8], limit: usize) -> Vec<u8> {
    let mut end = limit.min(bytes.len());
    while end > 0 && !bytes.is_char_boundary(end) {
        end -= 1;
    }
    bytes[..end].to_vec()
}

pub fn extension_of(path: &Path) -> String {
    path.extension().map(|ext| ext.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

pub fn media_kind(path: &Path) -> MediaKind {
    match extension_of(path).as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" => MediaKind::Image,
        "mp3" | "wav" | "ogg" | "m4a" | "flac" | "aac" => MediaKind::Audio,
        "mp4" | "webm" | "mov" | "mkv" | "avi" => MediaKind::Video,
        "txt" | "md" | "markdown" | "log" | "json" | "json5" | "csv" | "tsv" | "toml" | "yaml" | "yml"
        | "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "css" | "html" | "py" | "ps1" | "sh" | "ini" | "cfg" | "xml" => MediaKind::Text,
        _ => MediaKind::Other,
    }
}

pub fn mime_for(path: &Path) -> &'static str {
    match extension_of(path).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "aac" => "audio/aac",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "json" | "json5" => "application/json",
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        _ if media_kind(path) == MediaKind::Text => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}
