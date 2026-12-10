//! What Agent HUD keeps of the sessions it started through Antigravity's ACP
//! server: where each was started, so that a later message opens it there
//! without asking the server, and so that **nothing goes to a session it did
//! not start**.
//!
//! The server is never asked for its list of sessions. Upstream measured
//! that asking it opens the conversations the desktop app keeps in the same
//! Gemini folder and keeps a summary of each in its own; the notes here are
//! what stands in for that list, and they are the record of the sessions
//! this route actually manages.
use serde_json::json;
use std::path::{Path, PathBuf};

/// Holds the OS lock on a stable file. Windows releases it when the process
/// exits, including after a crash. Keeping the file in place avoids a second
/// process locking a replacement file while the original lock is held.
#[derive(Debug)]
pub struct Lock {
    path: PathBuf,
    _file: std::fs::File,
}

impl Lock {
    /// Takes the lock at `path`, making the folder it is in.
    pub fn acquire(path: &Path) -> Result<Self, super::wire::AcpError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| {
                super::wire::AcpError::Failed(format!("the server's folder could not be made: {e}"))
            })?;
        }
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false)
            .open(path).map_err(|error| super::wire::AcpError::Failed(format!(
                "the server's lock file could not be opened: {error}"
            )))?;
        match file.try_lock() {
            Ok(()) => Ok(Self { path: path.to_owned(), _file: file }),
            Err(std::fs::TryLockError::WouldBlock) => {
                Err(super::wire::AcpError::Unsupported(
                    "another copy of Agent HUD is running Antigravity's ACP server".to_owned(),
                ))
            }
            Err(error) => Err(super::wire::AcpError::Failed(format!(
                "the server's lock could not be taken: {error}"
            ))),
        }
    }

    /// Where the lock is.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// How long a note is kept after it was last written.
pub const KEPT: std::time::Duration = std::time::Duration::from_secs(90 * 24 * 3_600);

/// What Agent HUD noted of where a session was started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Noted {
    In(PathBuf),
    /// Nothing: it did not start the session, or forgot it since.
    Nowhere,
    /// A note it cannot read. Not the same as none: nothing goes either
    /// way, and the person is told why.
    Unreadable,
}

/// The notes, kept in one folder. None, and none is kept.
#[derive(Clone, Debug, Default)]
pub struct Notes {
    folder: Option<PathBuf>,
    prefix: String,
}

impl Notes {
    /// Notes kept in `folder`, which lasts beyond this run of the app.
    pub fn at(folder: PathBuf) -> Self {
        Self::at_prefix(folder, "antigravity")
    }

    /// Notes kept in `folder` namespaced by `prefix`.
    pub fn at_prefix(folder: PathBuf, prefix: &str) -> Self {
        Self { folder: Some(folder), prefix: prefix.to_owned() }
    }

    fn name_prefix(&self) -> &str {
        if self.prefix.is_empty() { "antigravity" } else { self.prefix.as_str() }
    }

    /// The file that says where `session` was started; none for an id that
    /// is no file name.
    fn file(&self, session: &str) -> Option<PathBuf> {
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        let named = !session.is_empty() && session.len() <= 128 && session.chars().all(plain);
        let kept = self.folder.as_ref()?;
        named.then(|| kept.join(format!("{}-{session}.json", self.name_prefix())))
    }

    /// Notes that Agent HUD started `session` in `folder`. Fails where it
    /// cannot be written: no later message then goes to the session.
    pub fn started(&self, session: &str, folder: &Path) -> Result<(), String> {
        let Some(file) = self.file(session) else {
            return Ok(());
        };
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let note = json!({ "folder": folder });
        let written = std::fs::write(&file, note.to_string()).map_err(|e| e.to_string());
        self.forget_old();
        written
    }

    /// The folder Agent HUD started `session` in.
    pub fn folder_of(&self, session: &str) -> Noted {
        let Some(file) = self.file(session) else {
            return Noted::Nowhere;
        };
        let bytes = match std::fs::read(&file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Noted::Nowhere,
            Err(_) => return Noted::Unreadable,
        };
        let note = serde_json::from_slice::<serde_json::Value>(&bytes).ok();
        let folder = note.as_ref().and_then(|note| note["folder"].as_str());
        match folder {
            Some(folder) => Noted::In(folder.into()),
            None => Noted::Unreadable,
        }
    }

    /// Whether Agent HUD started `session` through the server.
    pub fn is_own(&self, session: &str) -> bool {
        matches!(self.folder_of(session), Noted::In(_))
    }

    /// Every session this route manages, as the notes stand. This is the
    /// record of what the ACP helper actually owns.
    pub fn managed(&self) -> Vec<String> {
        self.list_with_folders().into_iter().map(|(id, _)| id).collect()
    }

    /// Returns `(session_id, folder)` pairs for every owned ACP session.
    pub fn list_with_folders(&self) -> Vec<(String, PathBuf)> {
        let Some(kept) = self.folder.as_ref() else {
            return Vec::new();
        };
        let Ok(entries) = std::fs::read_dir(kept) else {
            return Vec::new();
        };
        let prefix = format!("{}-", self.name_prefix());
        let mut sessions: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_str()?.to_owned();
                let id = name.strip_prefix(&prefix)?.strip_suffix(".json")?;
                match self.folder_of(id) {
                    Noted::In(folder) => Some((id.to_owned(), folder)),
                    _ => None,
                }
            })
            .collect();
        sessions.sort_by(|a, b| a.0.cmp(&b.0));
        sessions
    }

    /// Removes the note of `session`: nothing goes to it from now on.
    pub fn forget(&self, session: &str) {
        if let Some(file) = self.file(session) {
            let _ = std::fs::remove_file(file);
        }
    }

    /// Removes the notes last written longer ago than [`KEPT`].
    fn forget_old(&self) {
        let Some(kept) = self.folder.as_ref() else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(kept) else {
            return;
        };
        for note in entries.flatten() {
            let age = note
                .metadata()
                .and_then(|note| note.modified())
                .ok()
                .and_then(|written| written.elapsed().ok());
            if age.is_some_and(|age| age > KEPT) {
                let _ = std::fs::remove_file(note.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes() -> (tempfile::TempDir, Notes) {
        let dir = tempfile::tempdir().unwrap();
        let notes = Notes::at(dir.path().join("acp-sessions"));
        (dir, notes)
    }

    #[test]
    fn a_session_it_started_is_its_own_and_no_other_is() {
        let (_dir, notes) = notes();
        assert_eq!(notes.folder_of("c1"), Noted::Nowhere);
        assert!(!notes.is_own("c1"));
        notes.started("c1", Path::new("/p")).unwrap();
        assert_eq!(notes.folder_of("c1"), Noted::In("/p".into()));
        assert!(notes.is_own("c1"));
        assert_eq!(notes.managed(), ["c1"]);
    }

    #[test]
    fn a_note_that_cannot_be_read_is_not_the_same_as_none() {
        let (dir, notes) = notes();
        notes.started("c1", Path::new("/p")).unwrap();
        let file = dir.path().join("acp-sessions/antigravity-c1.json");
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(notes.folder_of("c1"), Noted::Unreadable);
        assert!(!notes.is_own("c1"));
        assert!(notes.managed().is_empty());
        std::fs::write(&file, "{}").unwrap();
        assert_eq!(notes.folder_of("c1"), Noted::Unreadable);
    }

    #[test]
    fn an_id_that_is_no_file_name_is_kept_nowhere() {
        let (_dir, notes) = notes();
        for id in ["", "../escape", "a/b", &"x".repeat(129)] {
            notes.started(id, Path::new("/p")).unwrap();
            assert_eq!(notes.folder_of(id), Noted::Nowhere, "{id}");
        }
        assert!(notes.managed().is_empty());
    }

    #[test]
    fn no_folder_keeps_nothing_and_says_nothing() {
        let notes = Notes::default();
        notes.started("c1", Path::new("/p")).unwrap();
        assert_eq!(notes.folder_of("c1"), Noted::Nowhere);
        assert!(notes.managed().is_empty());
    }

    #[test]
    fn a_forgotten_session_is_no_longer_managed() {
        let (_dir, notes) = notes();
        notes.started("c1", Path::new("/p")).unwrap();
        notes.started("c2", Path::new("/q")).unwrap();
        assert_eq!(notes.managed(), ["c1", "c2"]);
        notes.forget("c1");
        assert_eq!(notes.managed(), ["c2"]);
        assert_eq!(notes.folder_of("c1"), Noted::Nowhere);
    }

    #[test]
    fn one_copy_holds_the_servers_folder_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent-hud/agent-hud.lock");
        let held = Lock::acquire(&path).unwrap();
        assert!(path.is_file());
        let second = Lock::acquire(&path);
        assert!(matches!(second, Err(super::super::wire::AcpError::Unsupported(_))));
        drop(held);
        assert!(path.is_file());
        assert!(Lock::acquire(&path).is_ok());
    }
}
