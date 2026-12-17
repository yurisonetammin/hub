//! Classify a journal file before anything treats it as an empty history.

use super::journal::Record;
use std::path::Path;

pub(super) struct Opened {
    pub records: Vec<Record>,
    pub writable: bool,
    pub diagnosis: String,
}

const LIMIT: u64 = 4 * 1024 * 1024;

pub(super) fn open(directory: &Path) -> Opened {
    let path = directory.join("message-journal.json");
    let meta = match std::fs::metadata(&path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Opened { records: Vec::new(), writable: true, diagnosis: String::new() };
        }
        Err(err) => return frozen(format!("The message journal is unreadable: {err}")),
    };
    if meta.len() > LIMIT {
        return frozen("The message journal is over the size limit and was left untouched.".into());
    }
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) => return frozen(format!("The message journal is unreadable: {err}")),
    };
    match serde_json::from_slice(&bytes) {
        Ok(records) => Opened { records, writable: true, diagnosis: String::new() },
        Err(_) => frozen("The message journal is damaged and was left untouched.".into()),
    }
}

fn frozen(diagnosis: String) -> Opened {
    Opened { records: Vec::new(), writable: false, diagnosis }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_permission_and_size_keep_the_original_bytes() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let root = dir.path().join("mcp");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("message-journal.json");
        std::fs::write(&path, b"{not json").unwrap();
        let opened = open(&root);
        assert!(!opened.writable);
        assert!(opened.records.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), b"{not json");

        std::fs::write(&path, vec![b'x'; (LIMIT as usize) + 8]).unwrap();
        let opened = open(&root);
        assert!(!opened.writable);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), LIMIT + 8);
    }
}
