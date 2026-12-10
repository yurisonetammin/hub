//! What was verified of the ACP route, how, and what is still to be measured
//! on a real Antigravity Windows install.
//!
//! This is the verification matrix of work package H, phase 1. It is data,
//! not a claim: `Proof::Simulated` means the rule was exercised against a
//! simulated process (`fake`), which says nothing about the real server;
//! `Proof::PendingRealClient` means it was not exercised at all and must not
//! be shown as available.
use super::route;

/// How a capability of the route was, or was not, verified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proof {
    /// The rule was exercised against a simulated process. The real client
    /// has not been run.
    Simulated,
    /// Nothing ran it. Not available.
    PendingRealClient,
    /// The route does not do it.
    Unsupported,
}

/// One row of the matrix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// A stable id, for whoever reads the matrix.
    pub id: &'static str,
    /// What it is.
    pub what: &'static str,
    pub proof: Proof,
    /// What was, or is to be, run.
    pub how: &'static str,
    /// What a real measurement needs.
    pub needs: String,
}

/// The matrix, in the order of the task book's acceptance criteria.
pub fn matrix() -> Vec<Row> {
    vec![
        Row {
            id: "handshake",
            what: "The handshake: protocol version, what the server offers, its version",
            proof: Proof::Simulated,
            how: "initialize against the simulated server; an older version is refused before any session",
            needs: format!("agy acp on Windows {}+ to name its own version", route::OLDEST),
        },
        Row {
            id: "start",
            what: "A session Agent HUD starts itself, in a folder, with its first prompt",
            proof: Proof::Simulated,
            how: "session/new then session/prompt; where it was started is noted",
            needs: "a real signed-in agy acp --app-data-dir antigravity-agent-hud".to_owned(),
        },
        Row {
            id: "busy-queue",
            what: "A message that comes while a turn runs waits for that turn's end",
            proof: Proof::Simulated,
            how: "a second message while the simulated turn waits for a permission answer",
            needs: "a real turn that runs long enough to send into".to_owned(),
        },
        Row {
            id: "timeout",
            what: "An order that is not answered is uncertain, and is never sent again",
            proof: Proof::Simulated,
            how: "a simulated server that never answers session/new",
            needs: "a real server that stalls, or a network fault".to_owned(),
        },
        Row {
            id: "exit-cleanup",
            what: "Stopping cancels the running turn, closes the session, ends the server and gives the lock back",
            proof: Proof::Simulated,
            how: "stop while a simulated turn runs",
            needs: "a real turn running when Agent HUD quits".to_owned(),
        },
        Row {
            id: "explicit-failure",
            what: "A server's own error is reported in its words, and nothing is retried",
            proof: Proof::Simulated,
            how: "a simulated server that refuses a session and one that asks for a sign-in",
            needs: "a real server's refusals".to_owned(),
        },
        Row {
            id: "own-sessions-only",
            what: "Nothing goes to a session Agent HUD did not start, and the server is never asked for its list",
            proof: Proof::Simulated,
            how: "a message for an unnoted session leaves nothing on the wire; no session/list is ever written",
            needs: "a real desktop conversation open beside a session Agent HUD started".to_owned(),
        },
        Row {
            id: "permission-card",
            what: "A permission request becomes a card the person answers",
            proof: Proof::PendingRealClient,
            how: "not run: the simulated request is answered by the test, not through a card",
            needs: "a real tool call that asks, on a real signed-in server".to_owned(),
        },
        Row {
            id: "stop",
            what: "Stopping one turn of a running session",
            proof: Proof::PendingRealClient,
            how: "not run against a real turn; session/cancel is only written to the simulated server",
            needs: "a real turn, and what the server does with session/cancel".to_owned(),
        },
        Row {
            id: "steer",
            what: "A second prompt into a running turn (inserting an instruction)",
            proof: Proof::PendingRealClient,
            how: "not implemented: the route queues instead, and says so",
            needs: "whether the real server takes a second prompt in a running turn".to_owned(),
        },
        Row {
            id: "quota-sources",
            what: "A quota reading says whether it came from the language server, the status line or /usage",
            proof: Proof::Simulated,
            how: "quota_source::label over each source; an old status-line reading is out of date and not usable",
            needs: "a real reading from each source, and how long a status line stands".to_owned(),
        },
        Row {
            id: "desktop-takeover",
            what: "The ACP route does not take over the desktop app's conversations",
            proof: Proof::PendingRealClient,
            how: "guaranteed by construction: its own data folder, no session/list, notes of its own sessions only",
            needs: "a real desktop app open, with a conversation in a turn, while Agent HUD starts and sends".to_owned(),
        },
    ]
}

/// Whether `id` may be shown as available. Only what was verified at all
/// may be, and nothing here was verified on a real client.
pub fn available(id: &str) -> bool {
    matrix()
        .iter()
        .any(|row| row.id == id && row.proof == Proof::Simulated)
}

/// The rows that were measured on a real Antigravity Windows client. Empty
/// in phase 1: no real install and no authorized test account was available.
pub const MEASURED_ON_A_REAL_CLIENT: [&str; 0] = [];

/// Whether `id` was measured on a real Antigravity Windows client.
pub fn measured_on_a_real_client(id: &str) -> bool {
    MEASURED_ON_A_REAL_CLIENT.contains(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_five_the_task_book_names_are_all_exercised() {
        for id in ["handshake", "start", "busy-queue", "exit-cleanup", "explicit-failure"] {
            assert!(available(id), "{id}");
        }
    }

    #[test]
    fn a_permission_card_a_stop_and_a_steer_are_not_available_yet() {
        for id in ["permission-card", "stop", "steer"] {
            assert!(!available(id), "{id}");
            let row = matrix().into_iter().find(|row| row.id == id).unwrap();
            assert_eq!(row.proof, Proof::PendingRealClient);
            assert!(!row.needs.is_empty());
        }
    }

    #[test]
    fn nothing_in_phase_one_was_measured_on_a_real_client() {
        for row in matrix() {
            assert!(!measured_on_a_real_client(row.id), "{}", row.id);
        }
    }

    #[test]
    fn every_row_says_what_it_needs() {
        for row in matrix() {
            assert!(!row.id.is_empty() && !row.what.is_empty());
            assert!(!row.how.is_empty(), "{}", row.id);
            assert!(!row.needs.is_empty(), "{}", row.id);
        }
    }
}
