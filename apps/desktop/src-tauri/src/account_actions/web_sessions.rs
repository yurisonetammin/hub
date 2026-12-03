//! Persistent owner-only storage for captured web sign-in sessions
//! (`account-credentials/web/{provider}@{host}.json`), modeled on upstream `accounts/web.rs`.
use hud_core::agents::crypto::WebSession;
use hud_platform_win::acl::{private_directory, private_file};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_SESSION_BYTES: u64 = 256 * 1024;
const MAX_SESSIONS: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredWebSession {
    host: String,
    cookie: String,
    user_agent: String,
}

pub struct WebSessionsStore {
    directory: PathBuf,
    entries: Mutex<BTreeMap<String, WebSession>>,
}

impl WebSessionsStore {
    pub fn open(base_dir: &Path) -> Self {
        let directory = base_dir.join("account-credentials").join("web");
        let entries = load_all(&directory);
        Self {
            directory,
            entries: Mutex::new(entries),
        }
    }

    pub fn snapshot(&self) -> BTreeMap<String, WebSession> {
        self.entries
            .lock()
            .expect("WebSessionsStore mutex poisoned")
            .clone()
    }

    pub fn save(&self, key: &str, session: &WebSession) -> Result<(), String> {
        if !valid_key(key) || !valid_session(session) {
            return Err("Web sign-in session payload is invalid.".into());
        }
        let mut guard = self
            .entries
            .lock()
            .expect("WebSessionsStore mutex poisoned");
        if guard.get(key) == Some(session) {
            return Ok(());
        }
        if !guard.contains_key(key) && guard.len() >= MAX_SESSIONS {
            return Err("Too many stored web sign-in sessions.".into());
        }
        persist_file(&self.directory, key, session)?;
        guard.insert(key.to_owned(), session.clone());
        Ok(())
    }

    #[cfg(test)]
    pub fn remove(&self, key: &str) -> Result<(), String> {
        if !valid_key(key) {
            return Ok(());
        }
        let mut guard = self
            .entries
            .lock()
            .expect("WebSessionsStore mutex poisoned");
        guard.remove(key);
        let path = self.directory.join(format!("{key}.json"));
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key.contains('@')
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'@' | b'.' | b'-' | b'_'))
}

fn valid_session(s: &WebSession) -> bool {
    !s.host.is_empty()
        && !s.cookie.is_empty()
        && s.cookie.len() <= 128 * 1024
        && !s.cookie.bytes().any(|b| matches!(b, 0 | b'\r' | b'\n'))
        && !s.user_agent.is_empty()
        && !s.user_agent.bytes().any(|b| matches!(b, 0 | b'\r' | b'\n'))
}

pub fn load_all(directory: &Path) -> BTreeMap<String, WebSession> {
    let mut out = BTreeMap::new();
    let Ok(entries) = fs::read_dir(directory) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !valid_key(stem) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_SESSION_BYTES {
            continue;
        }
        let mut bytes = Vec::new();
        let Ok(file) = private_file(&path, false) else {
            continue;
        };
        if file
            .take(MAX_SESSION_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            continue;
        }
        let Ok(parsed) = serde_json::from_slice::<StoredWebSession>(&bytes) else {
            continue;
        };
        let session = WebSession {
            host: parsed.host,
            cookie: parsed.cookie,
            user_agent: parsed.user_agent,
        };
        if valid_session(&session) {
            out.insert(stem.to_owned(), session);
        }
    }
    out
}

fn persist_file(directory: &Path, key: &str, session: &WebSession) -> Result<(), String> {
    private_directory(directory)?;
    let stored = StoredWebSession {
        host: session.host.clone(),
        cookie: session.cookie.clone(),
        user_agent: session.user_agent.clone(),
    };
    let bytes = serde_json::to_vec(&stored).map_err(|e| e.to_string())?;
    let temp = directory.join(format!(".{key}.{}.tmp", uuid::Uuid::new_v4()));
    let res = (|| -> Result<(), String> {
        let mut file = private_file(&temp, true).map_err(|e| e.to_string())?;
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        file.flush().map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        fs::rename(&temp, directory.join(format!("{key}.json"))).map_err(|e| e.to_string())
    })();
    if res.is_err() {
        let _ = fs::remove_file(&temp);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_sessions_store_persists_loads_and_removes() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let store = WebSessionsStore::open(dir.path());
        assert!(store.snapshot().is_empty());

        let sess = WebSession {
            host: "www.workbuddy.cn".into(),
            cookie: "wb_sid=abc; uid=42".into(),
            user_agent: "AgentHUD-Test/1.0".into(),
        };
        store.save("workbuddy@www.workbuddy.cn", &sess).unwrap();

        let reopened = WebSessionsStore::open(dir.path());
        assert_eq!(reopened.snapshot().get("workbuddy@www.workbuddy.cn"), Some(&sess));

        reopened.remove("workbuddy@www.workbuddy.cn").unwrap();
        assert!(WebSessionsStore::open(dir.path()).snapshot().is_empty());
    }
}
