pub mod account;
pub mod cli;
pub mod quotas;
pub mod reducer;
pub mod service;
pub mod statusline;
pub mod transcript;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as os_probe;

#[cfg(not(windows))]
mod os_stub;
#[cfg(not(windows))]
use os_stub as os_probe;

use crate::agents::types::{AccountQuotaView, ScanContext, ScanOutput, TrackerState};
use std::path::PathBuf;

/// Returns all candidate `.gemini` root directories across host and WSL homes,
/// respecting `GEMINI_CLI_HOME` on the primary host home.
pub(crate) fn gemini_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(env_home) = std::env::var_os("GEMINI_CLI_HOME").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(env_home);
        if !roots.contains(&p) {
            roots.push(p);
        }
    }
    for home in &ctx.homes {
        let p = home.join(".gemini");
        if !roots.contains(&p) {
            roots.push(p);
        }
    }
    roots
}

/// Scans Antigravity JSONL transcripts across Desktop, IDE, and CLI surfaces.
pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for path in transcript::discover_transcripts(ctx) {
        out.extend(reducer::scan_transcript_file(&path, tracker, ctx.now_ms));
    }
    out
}

/// Polls official Antigravity account quotas using the 3-tier fallback chain:
/// 1. Local language server loopback RPC (`GetUserStatus` / `RetrieveUserQuotaSummary`)
/// 2. CLI status-line cached reports (`statusline.rs`)
/// 3. `agy -p /usage --output-format json` fallback (`cli.rs`)
pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    account::poll_accounts(ctx)
}
