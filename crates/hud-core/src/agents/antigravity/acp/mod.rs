//! Agent HUD's own route into Antigravity's command line over the Agent
//! Client Protocol (`agy acp`), kept apart from the three ways that already
//! read Antigravity: the desktop app, the IDE and the local language server.
//!
//! What this module is in phase 1 of work package H:
//!
//! - [`probe`]: where `agy.exe` and the IDE's launcher are on this computer,
//!   told apart, with the reason for every state it can be in.
//! - [`route`]: what the server is given, and what is refused.
//! - [`driver`]: the handshake, a start, a message into a session Agent HUD
//!   started, what waits for a turn's end, and what is done when it stops.
//! - [`own`]: the notes of the sessions this route actually manages, and the
//!   lock on the server's data folder.
//! - [`wire`]: the line transport.
//! - [`matrix`]: what was verified, how, and what is still 待实测.
//!
//! **No real Antigravity Windows install and no authorized test account was
//! available.** Everything here was verified against a simulated process
//! (`fake`, a child process that speaks the protocol), which says nothing
//! about the real server. Nothing is wired into the app: that is phase 2,
//! after work packages E and G.
pub mod driver;
pub mod matrix;
pub mod own;
pub mod probe;
pub mod route;
pub mod state;
pub mod wire;

#[cfg(test)]
mod fake;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

pub use driver::Driver;
pub use matrix::{Proof, Row};
pub use own::{Lock, Noted, Notes};
pub use probe::{Entry, EntryKind, Report, Source, State};
pub use route::{OLDEST, OWN_FOLDER};
pub use state::{About, Ask, Sent, StopReport, TurnEnd, TurnPiece};
pub use wire::{AcpError, AgentCommand, SessionOption};
