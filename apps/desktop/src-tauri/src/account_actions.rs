pub mod sign_in;
pub mod web_sessions;

use crate::AppSharedState;
use hud_core::{
    agents::eco::plans_relays::{normalize_manual_relay_host, ManualRelay, RelaySettings},
    watchers::refresh_account_quotas_now,
    HudSnapshot, HudStateManager,
};
use hud_l10n::tr;
use hud_platform_win::{
    acl::{private_directory, private_file},
    ipc::default_data_dir,
    wsl::discover_running_wsl_homes,
};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Manager, State, WebviewWindow};

type RelayEntries = BTreeMap<String, ManualRelay>;
const STORE_FILE: &str = "manual.json";
const MAX_RELAYS: usize = 64;
const MAX_BYTES: u64 = 512 * 1024;

pub struct ManualRelays {
    directory: PathBuf,
    entries: Mutex<Result<RelayEntries, String>>,
}

pub fn initialize(app: &AppHandle, manager: &HudStateManager, directory: Option<&Path>) {
    let base_dir = directory.map_or_else(default_data_dir, Path::to_owned);
    let web_store = web_sessions::WebSessionsStore::open(&base_dir);
    manager.replace_web_sessions(web_store.snapshot());
    app.manage(web_store);

    let directory = base_dir.join("relay-credentials");
    let entries = load(&directory);
    if let Ok(entries) = &entries {
        manager.replace_manual_relays(entries.clone());
    }
    app.manage(ManualRelays { directory, entries: Mutex::new(entries) });
}

fn load(directory: &Path) -> Result<RelayEntries, String> {
    let path = directory.join(STORE_FILE);
    if !path.try_exists().map_err(|error| error.to_string())? {
        return Ok(BTreeMap::new());
    }
    private_directory(directory)?;
    let mut bytes = Vec::new();
    private_file(&path, false).map_err(|error| error.to_string())?
        .take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    let entries: RelayEntries = serde_json::from_slice(&bytes)
        .map_err(|_| tr!("quota.relay_store_invalid"))?;
    if bytes.len() as u64 > MAX_BYTES || entries.len() > MAX_RELAYS
        || entries.iter().any(|(host, entry)| !entry.is_valid(host))
    {
        return Err(tr!("quota.relay_store_invalid"));
    }
    Ok(entries)
}

fn persist(directory: &Path, entries: &RelayEntries) -> Result<(), String> {
    let bytes = serde_json::to_vec(entries).map_err(|_| tr!("quota.relay_store_invalid"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(tr!("quota.relay_limit"));
    }
    private_directory(directory)?;
    let temp = directory.join(format!(".write-{}", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut file = private_file(&temp, true)?;
        file.write_all(&bytes)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, directory.join(STORE_FILE))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result.map_err(|error| error.to_string())
}

impl ManualRelays {
    fn update(
        &self,
        state: &HudStateManager,
        edit: impl FnOnce(&mut RelayEntries) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut store = self.entries.lock().map_err(|_| tr!("quota.relay_store_invalid"))?;
        let mut updated = store.as_ref().map_err(Clone::clone)?.clone();
        edit(&mut updated)?;
        persist(&self.directory, &updated)?;
        state.replace_manual_relays(updated.clone());
        *store = Ok(updated);
        Ok(())
    }
}

pub(super) fn require_ui_window(window: &WebviewWindow) -> Result<(), String> {
    let label = window.label();
    if !label.starts_with("hud-rail") && label != "hud-settings" {
        return Err("Open the HUD drawer or Settings to sign in.".into());
    }
    Ok(())
}

async fn refresh(manager: &HudStateManager) {
    let extra_homes = if manager.config().wsl_scan_enabled {
        discover_running_wsl_homes()
    } else {
        Vec::new()
    };
    refresh_account_quotas_now(manager, extra_homes).await;
}

fn refresh_in_background(manager: &HudStateManager) {
    let manager = manager.clone();
    tauri::async_runtime::spawn(async move { refresh(&manager).await; });
}

#[tauri::command]
pub async fn save_manual_relay(
    window: WebviewWindow,
    state: State<'_, AppSharedState>,
    store: State<'_, ManualRelays>,
    host: String,
    settings: RelaySettings,
    api_key: Option<String>,
) -> Result<HudSnapshot, String> {
    require_ui_window(&window)?;
    let host = normalize_manual_relay_host(&host).ok_or_else(|| tr!("quota.relay_origin_invalid"))?;
    store.update(&state.manager, |entries| {
        let api_key = api_key.as_deref().map(str::trim).filter(|value| !value.is_empty())
            .or_else(|| entries.get(&host).map(|entry| entry.api_key.as_str()))
            .ok_or_else(|| tr!("quota.relay_key_required"))?
            .to_owned();
        let entry = ManualRelay { settings, api_key };
        if !entry.is_valid(&host) {
            return Err(tr!("quota.relay_invalid"));
        }
        if !entries.contains_key(&host) && entries.len() >= MAX_RELAYS {
            return Err(tr!("quota.relay_limit"));
        }
        entries.insert(host, entry);
        Ok(())
    })?;
    refresh_in_background(&state.manager);
    Ok(state.manager.snapshot())
}

#[tauri::command]
pub async fn remove_manual_relay(
    window: WebviewWindow,
    state: State<'_, AppSharedState>,
    store: State<'_, ManualRelays>,
    host: String,
) -> Result<HudSnapshot, String> {
    require_ui_window(&window)?;
    let host = normalize_manual_relay_host(&host).ok_or_else(|| tr!("quota.relay_origin_invalid"))?;
    store.update(&state.manager, |entries| {
        entries.remove(&host);
        Ok(())
    })?;
    refresh_in_background(&state.manager);
    Ok(state.manager.snapshot())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_keys_round_trip_in_private_store_and_stay_out_of_snapshot() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let path = dir.path().join("relays");
        let host = "relay.example".to_owned();
        let key = "fixture-secret";
        let manager = HudStateManager::new(None, None, "fixture");
        let store = ManualRelays { directory: path.clone(), entries: Mutex::new(Ok(BTreeMap::new())) };
        store.update(&manager, |entries| {
            let settings = RelaySettings {
                display_name: Some("Team API".into()),
                display_group: Some("Work".into()),
                linked_account_id: Some("codex:fixture".into()),
                display_order: Some(3),
                ..RelaySettings::default()
            };
            entries.insert(host.clone(), ManualRelay { settings, api_key: key.into() });
            Ok(())
        }).unwrap();
        assert_eq!(load(&path).unwrap()[&host].api_key, key);
        let snapshot = manager.snapshot();
        let settings = &snapshot.config.relay_settings[&host];
        assert_eq!(settings, &load(&path).unwrap()[&host].settings);
        assert_eq!(settings.display_name.as_deref(), Some("Team API"));
        assert!(snapshot.account_analytics.relays.iter().any(|entry| entry.host == host && entry.manual));
        assert!(!serde_json::to_string(&snapshot).unwrap().contains(key));
        store.update(&manager, |entries| {
            entries.remove(&host);
            Ok(())
        }).unwrap();
        assert!(load(&path).unwrap().is_empty());
        assert!(manager.snapshot().account_analytics.relays.is_empty());
    }
}
