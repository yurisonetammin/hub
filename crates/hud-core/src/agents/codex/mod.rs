//! Codex deep protocol scanner & official quota reader.
pub mod account;
pub mod filter;
pub mod limits_rpc;
pub mod providers;
pub mod scanner;
pub mod session_limits;
pub mod transcript;
pub mod usage;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;
#[cfg(not(windows))]
mod unix_stub;
#[cfg(not(windows))]
use unix_stub as platform;

pub use scanner::{scan_codex_home, scan_rollout_file};

use crate::agents::types::{AccountQuotaView, ScanContext, ScanOutput, TrackerState};
use providers::discover_codex_homes;

/// Scans all discovered `CODEX_HOME` directories for rollout transcripts
/// (`.jsonl`, rollback `_<segment>.jsonl`, and `.jsonl.zst` / `.jsonl.zstd`),
/// emitting rich `SessionDelta` and 5-token `UsageDelta` records.
pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut output = ScanOutput::default();
    for home in discover_codex_homes(ctx) {
        scan_codex_home(&home, ctx.now_ms, tracker, &mut output);
    }
    output
}

/// Polls Codex account rate limits via `codex app-server` + rollout session fallback.
pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    account::poll_accounts(ctx)
}

#[cfg(test)]
#[path = "codex_tests.rs"]
mod tests;
