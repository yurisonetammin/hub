//! Client pages: one vendor product can be several clients that share an
//! `AgentKind` (Codex Desktop and Codex CLI) or a new product id.

mod cards;
mod catalog;
mod catalog_explicit;
mod discover;
mod features;
mod gate;
mod hook_path;
mod merge;
mod prefs;
mod readers;
mod refresh;
mod resolve;
mod timeout;

#[cfg(windows)]
mod facts_windows;
#[cfg(not(windows))]
mod facts_stub;
#[cfg(not(windows))]
mod install_stub;
mod installation;
#[cfg(windows)]
mod install_store_windows;
#[cfg(windows)]
mod install_windows;

pub use cards::{build_cards, CardInput, ClientCard, LogSummary};
pub use catalog::{by_id, share_group, vendor_of, ClientDef};
pub use discover::{cached_facts, current_facts, launch_path, presence_for, HostFacts};
pub use installation::{
    capabilities, custom_note, custom_path_problem, find as find_finding, forget_saved_paths, install_for,
    install_for_cached, installation, installation_cached, open_program, probe_begin, probe_end, probes_running,
    publish_program_paths, publish_program_paths_from_config, refresh_installation, resolve, run_program,
    saved_program_path, selected_program, start_program, with_session_findings, Candidate, Capability, Finding,
    Installation, Programs, Scan, ITEM_INSTALLED, ITEM_OPEN, ITEM_REACHABLE, ITEM_SEND, ITEM_START, ITEM_STOP,
};
pub use gate::{
    accepts_interaction, allow_notify, client_enabled, client_safe_auto, hide_disabled,
};
pub use hook_path::resolve_hook_exe;
pub use prefs::{apply_pref, PrefPatch};
pub use readers::{
    parse_command_code, parse_manus_tasks, parse_muse_log, parse_prime_transcripts, read_log,
};
pub use refresh::{begin as refresh_begin, finish as refresh_finish, is_running as refresh_running};
pub use resolve::client_id;
pub use timeout::{
    configured_timeout_secs, effective_timeout, snap_choice, CHOICES_SECS, HOOK_CAP_SECS,
};

#[cfg(test)]
mod tests;
