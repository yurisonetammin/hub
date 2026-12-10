//! Synthetic mixed load for scan and look timing: a Codex rollout that keeps
//! growing while hundreds of Antigravity-style transcripts are rewritten around
//! it, all inside temporary directories with generated content (no real client
//! session is ever touched). Timing run, repeat a few times and compare medians:
//!   cargo test -p hud-core perf_ --locked --ignored -- --nocapture
//!
//! Split by responsibility: `fixture` builds the tree and writes into it,
//! `scan` runs the family-gated scanners, `harness` drives looks and passes and
//! turns them into numbers, `tests` holds the ignored timing entries.

#[path = "perf_load/fixture.rs"]
mod fixture;
#[path = "perf_load/harness.rs"]
mod harness;
#[path = "perf_load/scan.rs"]
mod scan;
#[path = "perf_load/tests.rs"]
mod tests;

pub(super) use fixture::Load;
pub(super) use scan::pass_gated;
