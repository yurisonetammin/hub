pub mod account;
mod select;
pub mod periods;
pub mod sessions;
pub mod sign_in;
pub mod turn_log;

#[cfg(test)]
mod tests;

use crate::agents::types::{AccountQuotaView, ScanContext, ScanOutput, TrackerState};
use std::collections::HashSet;
use std::path::PathBuf;

/// Locates Cursor's `User/globalStorage/state.vscdb` across Windows AppData and Linux/WSL homes.
pub fn discover_state_dbs(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    if let Some(appdata) = &ctx.appdata {
        let p = appdata
            .join("Cursor")
            .join("User")
            .join("globalStorage")
            .join("state.vscdb");
        if p.is_file() && seen.insert(p.clone()) {
            out.push(p);
        }
    }
    for home in &ctx.homes {
        let candidates = [
            home.join(".config")
                .join("Cursor")
                .join("User")
                .join("globalStorage")
                .join("state.vscdb"),
            home.join("Library")
                .join("Application Support")
                .join("Cursor")
                .join("User")
                .join("globalStorage")
                .join("state.vscdb"),
        ];
        for p in candidates {
            if p.is_file() && seen.insert(p.clone()) {
                out.push(p);
            }
        }
    }
    out
}

/// Locates directories containing Cursor agent turn logs (`clients/cursor/turns-*.jsonl`).
pub fn discover_turn_log_dirs(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    if let Some(env_dir) = std::env::var_os("AGENTHUD_DATA_DIR") {
        let p = PathBuf::from(env_dir).join("clients").join("cursor");
        if p.is_dir() && seen.insert(p.clone()) {
            dirs.push(p);
        }
    }
    for base in [ctx.appdata.as_ref(), ctx.local_appdata.as_ref()]
        .into_iter()
        .flatten()
    {
        for app_dir in ["agent-hud", "app.agenthud.win", "app.agenthud.mac"] {
            let p = base.join(app_dir).join("clients").join("cursor");
            if p.is_dir() && seen.insert(p.clone()) {
                dirs.push(p);
            }
        }
    }
    for home in &ctx.homes {
        let p = home
            .join(".local")
            .join("share")
            .join("app.agenthud.linux")
            .join("clients")
            .join("cursor");
        if p.is_dir() && seen.insert(p.clone()) {
            dirs.push(p);
        }
    }
    dirs
}

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for db_path in discover_state_dbs(ctx) {
        out.extend(sessions::scan_state_db(&db_path, ctx.now_ms, tracker));
    }
    for dir in discover_turn_log_dirs(ctx) {
        out.extend(sessions::scan_turn_logs_dir(&dir, tracker));
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    account::poll_accounts(ctx)
}
