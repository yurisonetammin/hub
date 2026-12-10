//! What stands behind each answered question about a client. Installing,
//! opening, starting a session, reaching a session, sending and stopping are
//! separate answers: each carries its own state, its own reason and the
//! evidence it stands on, and none of them is merged into one boolean.
use super::{Candidate, Installation, Scan, SRC_CUSTOM};
use serde::Serialize;

/// A program was found and the client is on this computer.
pub const ITEM_INSTALLED: &str = "installed";
/// Opening the client itself — the program to run, which says nothing about
/// whether Agent HUD can drive a session in it.
pub const ITEM_OPEN: &str = "open";
/// Agent HUD can start a session in this client by itself.
pub const ITEM_START: &str = "start";
/// A session of this client is reachable right now.
pub const ITEM_REACHABLE: &str = "reachable";
/// Agent HUD has a route that delivers a message to this client.
pub const ITEM_SEND: &str = "send";
/// Agent HUD can stop a turn of this client.
pub const ITEM_STOP: &str = "stop";

pub const YES: &str = "yes";
pub const NO: &str = "no";
pub const UNKNOWN: &str = "unknown";

#[derive(Clone, Debug, Serialize)]
pub struct Finding {
    pub item: &'static str,
    /// `yes` / `no` / `unknown`. An unanswered question stays `unknown`; it
    /// never collapses into `no`.
    pub state: &'static str,
    pub reason: Option<&'static str>,
    /// What the answer stands on: paths, where they came from, the places
    /// that were probed, the route or the session id.
    pub evidence: Vec<String>,
}

impl Finding {
    pub fn yes(item: &'static str, evidence: Vec<String>) -> Self {
        Self { item, state: YES, reason: None, evidence }
    }

    pub fn no(item: &'static str, reason: &'static str, evidence: Vec<String>) -> Self {
        Self { item, state: NO, reason: Some(reason), evidence }
    }

    pub fn unknown(item: &'static str, reason: &'static str, evidence: Vec<String>) -> Self {
        Self { item, state: UNKNOWN, reason: Some(reason), evidence }
    }

    /// `yes` / `no` from an answer the host already made, keeping `None` as
    /// unknown so a question that was not asked is never read as a refusal.
    pub fn from_answer(item: &'static str, answer: Option<bool>, reason: Option<&'static str>, evidence: Vec<String>) -> Self {
        match answer {
            Some(true) => Self::yes(item, evidence),
            Some(false) => Self::no(item, reason.unwrap_or("unsupported"), evidence),
            None => Self::unknown(item, reason.unwrap_or("unknown"), evidence),
        }
    }

    pub fn is_yes(&self) -> bool {
        self.state == YES
    }
}

pub fn find<'a>(findings: &'a [Finding], item: &str) -> Option<&'a Finding> {
    findings.iter().find(|row| row.item == item)
}

/// The two program answers: opening the client and starting a session in it
/// are different questions and a desktop application only answers the first.
#[derive(Clone, Debug)]
pub struct Programs {
    pub open: Option<String>,
    pub open_reason: Option<&'static str>,
    pub start: Option<String>,
    pub start_reason: Option<&'static str>,
}

/// `kind` is `desktop` / `cli` / `ide`; `launch` is the catalog's own
/// declaration that the client can be started. A session can only be started
/// by running a command-line program, so a desktop or IDE client answers
/// `desktop_app` for `start` however well it is installed.
pub fn programs(kind: &str, launch: bool, installed: bool, unusable: Option<&'static str>, selected: Option<&Candidate>) -> Programs {
    let open = selected.map(|picked| picked.path.clone());
    let open_reason = match (&open, installed) {
        (Some(_), _) => None,
        (None, false) => unusable.or(Some("not_installed")),
        (None, true) => Some("no_program_path"),
    };
    let start_reason = if !launch {
        Some("unsupported")
    } else if kind != "cli" {
        Some("desktop_app")
    } else if open.is_none() {
        open_reason.or(Some("not_installed"))
    } else {
        None
    };
    let start = start_reason.is_none().then(|| open.clone()).flatten();
    Programs { open, open_reason, start, start_reason }
}

/// The evidence for `installed`, `open` and `start`, from the same resolve
/// that produced the selection.
pub fn evidence(
    presence: &str,
    installed: bool,
    unusable: Option<&'static str>,
    selected: Option<&Candidate>,
    programs: &Programs,
    scan: &Scan,
    custom_problem: Option<&'static str>,
) -> Vec<Finding> {
    let mut proof = vec![format!("presence: {presence}")];
    if let Some(picked) = selected {
        proof.push(format!("program: {} ({})", picked.path, picked.source));
    } else {
        proof.push(format!("no program path among {} probed places", scan.probed.len()));
    }
    if let Some(problem) = custom_problem {
        proof.push(format!("custom path: {problem}"));
    }
    let usable = scan.candidates.iter().filter(|candidate| candidate.usable).count();
    proof.push(format!("usable copies found: {usable}"));
    let installed_row = if installed {
        Finding::yes(ITEM_INSTALLED, proof.clone())
    } else {
        Finding::no(ITEM_INSTALLED, unusable.unwrap_or("not_installed"), proof.clone())
    };
    let open_row = match (&programs.open, programs.open_reason) {
        (Some(path), _) => Finding::yes(ITEM_OPEN, vec![format!("program: {path}")]),
        (None, Some(reason)) => Finding::no(ITEM_OPEN, reason, proof.clone()),
        (None, None) => Finding::unknown(ITEM_OPEN, "unknown", proof.clone()),
    };
    let start_row = match (&programs.start, programs.start_reason) {
        (Some(path), _) => Finding::yes(ITEM_START, vec![format!("program: {path}")]),
        (None, Some(reason)) => Finding::no(ITEM_START, reason, proof),
        (None, None) => Finding::unknown(ITEM_START, "unknown", proof),
    };
    vec![installed_row, open_row, start_row]
}

/// Appends the session-side answers a host made, keeping the program-side
/// ones in front so both the settings page and `list_sessions` read one list.
pub fn with_session_findings(install: &Installation, extra: Vec<Finding>) -> Vec<Finding> {
    let mut all = install.findings.clone();
    for row in extra {
        if all.iter().all(|have| have.item != row.item) {
            all.push(row);
        }
    }
    all
}

/// The reason a custom path is not the one in use, for display.
pub fn custom_note(install: &Installation) -> Option<&'static str> {
    install.custom_problem.or_else(|| install.custom_path.as_ref().and_then(|_| {
        install.candidates.iter().find(|candidate| candidate.source == SRC_CUSTOM).and_then(|candidate| candidate.reason)
    }))
}
