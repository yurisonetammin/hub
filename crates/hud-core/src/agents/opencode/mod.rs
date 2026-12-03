pub mod account;
pub mod legacy;
pub mod observer;
pub mod query;
pub mod sqlite;

#[cfg(test)]
mod tests;

use crate::agents::types::{AccountQuotaView, ScanContext, ScanOutput, TrackerState};
use crate::protocol::AgentKind;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

/// Descriptor for each OpenCode-family client sharing the OpenCode SQLite schema.
#[derive(Debug, Clone, Copy)]
pub struct StoreSpec {
    pub kind: AgentKind,
    pub id_prefix: &'static str,
    pub folder: &'static str,
    pub database: &'static str,
    pub legacy_json: bool,
    pub copies_prefix: Option<&'static str>,
    pub import_tables: &'static [&'static str],
    pub nested_users_profiles: bool,
}

pub const OPENCODE_STORE: StoreSpec = StoreSpec {
    kind: AgentKind::OpenCode,
    id_prefix: "opencode",
    folder: "opencode",
    database: "opencode.db",
    legacy_json: true,
    copies_prefix: None,
    import_tables: &[],
    nested_users_profiles: false,
};

pub const KILO_STORE: StoreSpec = StoreSpec {
    kind: AgentKind::Kilo,
    id_prefix: "kilo",
    folder: "kilo",
    database: "kilo.db",
    legacy_json: false,
    copies_prefix: Some("ses_migrated_"),
    import_tables: &[],
    nested_users_profiles: false,
};

pub const MIMO_CODE_STORE: StoreSpec = StoreSpec {
    kind: AgentKind::MimoCode,
    id_prefix: "mimocode",
    folder: "mimocode",
    database: "mimocode.db",
    legacy_json: false,
    copies_prefix: None,
    import_tables: &["external_import", "claude_import"],
    nested_users_profiles: false,
};

pub const TELEAGENT_STORE: StoreSpec = StoreSpec {
    kind: AgentKind::TeleAgent,
    id_prefix: "teleagent",
    folder: "TeleAgent",
    database: "teleagent.db",
    legacy_json: false,
    copies_prefix: None,
    import_tables: &[],
    nested_users_profiles: true,
};

pub const ALL_STORES: [StoreSpec; 4] = [
    OPENCODE_STORE,
    KILO_STORE,
    MIMO_CODE_STORE,
    TELEAGENT_STORE,
];

fn data_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        if p.is_dir() && seen.insert(p.clone()) {
            roots.push(p);
        }
    };

    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        push(PathBuf::from(xdg));
    }
    for home in &ctx.homes {
        push(home.join(".local").join("share"));
    }
    if let Some(local) = &ctx.local_appdata {
        push(local.clone());
    }
    if let Some(appdata) = &ctx.appdata {
        push(appdata.clone());
    }
    roots
}

pub(crate) fn discover_store_dirs(ctx: &ScanContext, store: &StoreSpec) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    for root in data_roots(ctx) {
        let base = root.join(store.folder);
        if !base.is_dir() {
            continue;
        }
        if store.nested_users_profiles {
            let users = base.join("users");
            if let Ok(entries) = fs::read_dir(&users) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let valid_name = p
                        .file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|n| !n.contains(' ') && !n.is_empty());
                    if p.is_dir() && valid_name && seen.insert(p.clone()) {
                        dirs.push(p);
                    }
                }
            }
        } else if seen.insert(base.clone()) {
            dirs.push(base);
        }
    }
    dirs
}

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for store in &ALL_STORES {
        for dir in discover_store_dirs(ctx, store) {
            let db_path = dir.join(store.database);
            if db_path.is_file() {
                out.extend(sqlite::scan_db(&db_path, store, ctx.now_ms, tracker));
            }
            if store.legacy_json {
                out.extend(legacy::scan_legacy_dir(&dir, tracker));
            }
            let turns_dir = dir.join("agent-hud").join("turns");
            if turns_dir.is_dir() {
                out.extend(observer::scan_turn_dir(&turns_dir, store.kind, tracker));
            }
        }
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    account::poll_accounts(ctx)
}
