//! Elsewhere than Windows an Agent HUD update does not stop Codex's tool
//! servers, so there is never cut evidence to report.
use super::state::CodexEvidence;
use std::path::Path;

pub(super) fn codex_process_evidence(_own_exe: &Path) -> CodexEvidence {
    CodexEvidence::default()
}
