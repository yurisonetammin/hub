//! The person's saved program paths, published from the configuration.
//!
//! The settings page reads the configuration directly. The real execution
//! entries — the delivery routes, the start candidates and `list_sessions` —
//! have no configuration handle of their own, so the saved paths are
//! published here and every one of them selects the program the settings page
//! shows. A stale entry can never pin a client: the path is re-validated on
//! every resolve, and a path that no longer resolves is reported and the
//! automatic order decides again.
use crate::protocol::HudConfig;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

static SAVED: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Replaces the published paths with the ones the configuration holds.
pub fn publish<'a>(paths: impl IntoIterator<Item = (&'a str, &'a str)>) {
    let Ok(mut guard) = SAVED.lock() else { return };
    guard.clear();
    for (id, path) in paths {
        if !path.trim().is_empty() {
            guard.insert(id.to_ascii_lowercase(), path.to_string());
        }
    }
}

/// Publishes paths at app startup and when the program preference changes.
pub fn publish_config(config: &HudConfig) {
    publish(config.client_prefs
        .iter()
        .filter_map(|(id, pref)| pref.program_path.as_deref().map(|path| (id.as_str(), path))));
}

/// The saved path for one client, if the person set one.
pub fn saved(client_id: &str) -> Option<String> {
    SAVED.lock().ok().and_then(|guard| guard.get(&client_id.to_ascii_lowercase()).cloned())
}

/// Forgets every published path. Used by tests that need a clean machine.
pub fn forget() {
    if let Ok(mut guard) = SAVED.lock() {
        guard.clear();
    }
}
