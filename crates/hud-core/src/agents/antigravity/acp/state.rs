//! What the ACP driver reads of a server and reports of a turn. Nothing here
//! touches a process; the driver (`driver`) does.
use serde_json::Value;
use std::collections::BTreeSet;

/// What an agent's server said of itself when it was started
/// (`initialize`): its version, what it offers, and the ways it can be
/// signed in to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub version: Option<String>,
    /// What it offers of its sessions: "load", "resume", "close".
    pub offers: BTreeSet<String>,
    /// The ways it can be signed in to, by their ids.
    pub sign_ins: Vec<String>,
}

/// How a turn ended, by the answer to its prompt and what the agent wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnEnd {
    /// Why the agent stopped, as the protocol names it ("end_turn",
    /// "refusal", "cancelled"); none where it gave no answer.
    pub stop: Option<String>,
    /// The agent's error, where the turn ended with one after it took the
    /// prompt.
    pub error: Option<String>,
    /// The last words the agent wrote in the turn; none where it said
    /// nothing.
    pub words: Option<String>,
}

/// A permission request to put to the person. Nothing here answers one: the
/// driver's caller does, through `Driver::answer`.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// This run's number for the request.
    pub id: u64,
    pub session: String,
    pub title: String,
    /// The tool's kind as the protocol names it ("execute", "edit").
    pub kind: Option<String>,
    /// The tool's input as the agent reports it, or null.
    pub input: Value,
    /// Every answer the agent offers, as `(optionId, kind)`.
    pub options: Vec<(String, String)>,
    /// The tool call's id as the agent names it, when it names one.
    pub call: Option<String>,
    /// Whether this is a question to the person rather than a tool's
    /// permission: no rule answers one, and it is never approved
    /// automatically.
    pub question: bool,
    /// The request's JSON-RPC id, kept for the answer.
    pub(crate) rpc: Value,
}

/// What became of a message handed to the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    /// The server took it.
    Sent,
    /// A turn Agent HUD sent runs in the session; it waits for that turn's
    /// end and goes in then.
    Queued,
}

/// How a driver that was told to stop went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StopReport {
    /// Sessions whose running turn was asked to stop.
    pub cancelled: Vec<String>,
    /// Sessions that were closed.
    pub closed: Vec<String>,
    /// The sessions this route managed when it stopped.
    pub managed: Vec<String>,
    /// The server's process ended by itself.
    pub exited: bool,
    /// The server's process had to be killed.
    pub killed: bool,
    /// The lock on the server's data folder was given back.
    pub lock_released: bool,
}

/// One piece of a turn the workbench can store without the driver's cap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnPiece {
    pub session: String,
    pub role: String,
    pub kind: String,
    pub key: String,
    pub text: String,
}

/// A turn Agent HUD sent that has not ended, in one session.
#[derive(Clone, Debug, Default)]
pub(crate) struct Turn {
    /// The turn showed itself, so the agent took its prompt.
    pub(crate) shown: bool,
    /// What the agent wrote since its last tool call.
    pub(crate) words: String,
}

/// A message that waits for the end of a turn in its session.
#[derive(Clone, Debug)]
pub(crate) struct Queued {
    pub(crate) session: String,
    pub(crate) text: String,
    pub(crate) options: Vec<super::wire::SessionOption>,
}
