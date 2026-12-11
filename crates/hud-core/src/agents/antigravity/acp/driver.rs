//! Agent HUD's way into Antigravity's ACP server (`agy acp`): the handshake,
//! a new session, a message into a session Agent HUD started, what waits for
//! a turn's end, and what is done when it stops.
//!
//! Two rules are kept here and nowhere else:
//!
//! 1. **The server is never asked for its list of sessions.** Upstream
//!    measured that asking it opens the conversations the desktop app keeps
//!    in the same Gemini folder. `Notes` stands in for that list.
//! 2. **Nothing goes to a session Agent HUD did not start** through this
//!    route (`Notes::folder_of`).
//!
//! Every order has a budget. One that is not answered within it is
//! `Uncertain`: its words may have left, and it must not be sent again.
use super::own::{Lock, Notes};
use super::route;
use super::state::{About, Ask, Queued, StopReport, Turn, TurnEnd, TurnPiece};
use super::wire::{self, AcpError, AgentCommand, Conn};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

/// How much of what an agent wrote is kept: its end.
const SAID: usize = 2_000;

/// The updates that are part of a turn. An agent sends the others at any
/// time, as when it opens a session.
const IN_TURN: [&str; 6] = [
    "user_message_chunk",
    "agent_message_chunk",
    "agent_thought_chunk",
    "tool_call",
    "tool_call_update",
    "plan",
];

/// One server, and what this run knows of its sessions.
pub struct Driver {
    conn: Conn,
    about: About,
    notes: Notes,
    lock: Option<Lock>,
    /// How long an agent that shows nothing of a turn has to turn its prompt
    /// down.
    quiet: Duration,
    /// How long an order waits for its answer.
    budget: Duration,
    next_id: u64,
    /// The server has said something that is a message: from here on
    /// anything else it writes is a failure.
    strict: bool,
    sent: Vec<String>,
    pending: HashMap<u64, (String, Option<String>)>,
    outcomes: HashMap<u64, Result<Value, Value>>,
    turns: HashMap<String, Turn>,
    open: BTreeSet<String>,
    queue: Vec<Queued>,
    asks: Vec<Ask>,
    ask_ids: u64,
    ended: HashMap<String, TurnEnd>,
    pieces: Vec<TurnPiece>,
    mcp: Value,
    unnoted: Option<String>,
    errors: Vec<AcpError>,
}

impl Driver {
    /// Starts `command` and shakes hands with it. Fails, and ends the
    /// server, where it is older than is driven or answers no handshake.
    pub fn start(
        command: &AgentCommand,
        notes: Notes,
        quiet: Duration,
        budget: Duration,
    ) -> Result<Self, AcpError> {
        Self::start_with_policy(command, notes, quiet, budget, Some(route::OLDEST))
    }

    /// Starts `command` with an optional minimum `agentInfo.version` gate.
    pub fn start_with_policy(
        command: &AgentCommand,
        notes: Notes,
        quiet: Duration,
        budget: Duration,
        min_version: Option<&str>,
    ) -> Result<Self, AcpError> {
        let lock = command.lock.as_deref().map(Lock::acquire).transpose()?;
        let conn = Conn::spawn(command)?;
        let mut driver = Self {
            conn,
            about: About::default(),
            notes,
            lock,
            quiet,
            budget,
            next_id: 0,
            strict: false,
            sent: Vec::new(),
            pending: HashMap::new(),
            outcomes: HashMap::new(),
            turns: HashMap::new(),
            open: BTreeSet::new(),
            queue: Vec::new(),
            asks: Vec::new(),
            ask_ids: 0,
            ended: HashMap::new(),
            pieces: Vec::new(),
            mcp: json!([]),
            unnoted: None,
            errors: Vec::new(),
        };
        let hello = driver.ask(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false } },
                "clientInfo": { "name": "agent-hud", "version": env!("CARGO_PKG_VERSION") },
            }),
            false,
        )?;
        driver.about = about_of(&hello);
        if let Some(oldest) = min_version {
            let label = if command.client == "antigravity" { route::NAME } else { command.client.as_str() };
            if let Some(words) = route::too_old_for(driver.about.version.as_deref(), oldest, label) {
                driver.stop();
                return Err(AcpError::Old(words));
            }
        }
        Ok(driver)
    }

    /// What the server said of itself.
    pub fn about(&self) -> &About {
        &self.about
    }

    /// The server process id, so the workbench can stop a managed turn.
    pub fn pid(&self) -> u32 {
        self.conn.pid()
    }

    /// Every method this driver wrote, in order.
    pub fn sent(&self) -> &[String] {
        &self.sent
    }

    /// The notes of the sessions this route manages.
    pub fn notes(&self) -> &Notes {
        &self.notes
    }

    /// The permission requests that wait for the person.
    pub fn asks(&self) -> &[Ask] {
        &self.asks
    }

    /// Whether a turn Agent HUD sent still runs in `session`.
    pub fn turn_running(&self, session: &str) -> bool {
        self.turns.contains_key(session)
    }

    /// How the last turn in `session` ended. A turn that is still running
    /// hides the previous end, so a second prompt cannot replay it.
    pub fn ended(&self, session: &str) -> Option<&TurnEnd> {
        if self.turns.contains_key(session) {
            None
        } else {
            self.ended.get(session)
        }
    }

    /// Text, thinking, and tool updates since the last drain. The driver's
    /// own end buffer stays capped; these pieces are the uncut stream.
    pub fn drain_updates(&mut self) -> Vec<TurnPiece> {
        std::mem::take(&mut self.pieces)
    }

    /// MCP servers passed to the next `session/new` or session open.
    pub fn set_mcp_servers(&mut self, servers: Value) {
        self.mcp = if servers.is_array() { servers } else { json!([]) };
    }

    /// Why the session's folder could not be noted, where it could not.
    pub fn unnoted(&self) -> Option<&str> {
        self.unnoted.as_deref()
    }

    /// The errors of the messages that went in on their own, after a turn
    /// ended.
    pub fn errors(&self) -> &[AcpError] {
        &self.errors
    }

    /// Closes every open session, ends the server and gives the lock back.
    pub fn stop(mut self) -> StopReport {
        let mut cancelled = Vec::new();
        for session in self.turns.keys().cloned().collect::<Vec<_>>() {
            if self.cancel(&session) {
                cancelled.push(session);
            }
        }
        let mut closed = Vec::new();
        for session in self.open.iter().cloned().collect::<Vec<_>>() {
            if self.close(&session) {
                closed.push(session);
            }
        }
        let managed = self.notes.managed();
        let Self { conn, lock, .. } = self;
        let ended = conn.end();
        drop(lock);
        StopReport {
            cancelled,
            closed,
            managed,
            exited: ended.exited,
            killed: ended.killed,
            lock_released: true,
        }
    }
}

/// What the answer to `initialize` says of the server.
fn about_of(hello: &Value) -> About {
    let capabilities = &hello["agentCapabilities"];
    let mut offers = BTreeSet::new();
    if capabilities["loadSession"].as_bool().unwrap_or(false) {
        offers.insert("load".to_owned());
    }
    for (name, key) in [("resume", "resume"), ("close", "close")] {
        if !capabilities["sessionCapabilities"][key].is_null() {
            offers.insert(name.to_owned());
        }
    }
    About {
        version: hello["agentInfo"]["version"]
            .as_str()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned),
        offers,
        sign_ins: hello["authMethods"]
            .as_array()
            .map(|ways| {
                ways.iter()
                    .filter_map(|way| way["id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// A server's error as the person is told it.
fn refusal(error: &Value) -> AcpError {
    let (code, words) = wire::error_words(error);
    if code == Some(-32000) || words.to_ascii_lowercase().contains("authentication required") {
        return AcpError::SignedOut(words);
    }
    AcpError::Failed(words)
}

mod sessions;
mod turns;
