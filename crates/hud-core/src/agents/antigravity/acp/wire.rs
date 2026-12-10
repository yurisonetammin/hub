//! The line transport to an agent's own Agent Client Protocol server: one
//! JSON-RPC message a line, orders on the child's standard input and
//! answers on its standard output.
//!
//! Nothing here is specific to Antigravity. A line that is no JSON object is
//! passed on as `Line::Other` and the driver decides what it means: a
//! server that prints a banner before its first answer is tolerated, one
//! that prints in the middle of a conversation is not.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How long a child that was told to end has to end before it is killed.
const END_GRACE: Duration = Duration::from_secs(5);

/// How an agent's protocol server is run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentCommand {
    /// The agent's provider id; one process serves each.
    pub client: String,
    pub executable: PathBuf,
    pub arguments: Vec<String>,
    /// Added to the environment the server is started in.
    pub environment: BTreeMap<String, String>,
    /// A file kept while the server runs, for an agent whose data folder
    /// only one process may work in.
    pub lock: Option<PathBuf>,
}

/// One of a session's options as the agent names it, and the value it is
/// set to (`session/set_config_option`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionOption {
    pub id: String,
    pub value: String,
}

/// Why an agent did not take a session or a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AcpError {
    /// The session is busy: another instance of the agent has it, or a turn
    /// runs there.
    InUse(String),
    /// It cannot be done here: the agent offers no way to open an existing
    /// session, or another copy of Agent HUD holds the server's folder.
    Unsupported(String),
    /// It was not done, as the agent reported, or it never left for it.
    Failed(String),
    /// Nobody can tell whether the agent took it: its words may have left,
    /// and no answer came. It must not be sent again.
    Uncertain(String),
    /// The server is older than is driven: the version it named itself by,
    /// or nothing where it named none.
    Old(String),
    /// The agent asks for a sign-in, by the protocol's own error for that
    /// (`auth_required`, -32000) or its words.
    SignedOut(String),
}

impl AcpError {
    /// The error's words, whichever it is.
    pub fn words(&self) -> &str {
        match self {
            AcpError::InUse(words)
            | AcpError::Unsupported(words)
            | AcpError::Failed(words)
            | AcpError::Uncertain(words)
            | AcpError::Old(words)
            | AcpError::SignedOut(words) => words,
        }
    }

    /// The error's kind, as the person is told it.
    pub fn kind(&self) -> &'static str {
        match self {
            AcpError::InUse(_) => "inUse",
            AcpError::Unsupported(_) => "unsupported",
            AcpError::Failed(_) => "failed",
            AcpError::Uncertain(_) => "uncertain",
            AcpError::Old(_) => "old",
            AcpError::SignedOut(_) => "signedOut",
        }
    }
}

/// One line the server wrote.
#[derive(Debug)]
pub enum Line {
    Json(Value),
    Other(String),
}

/// What the next read gave.
#[derive(Debug)]
pub enum Next {
    Line(Line),
    /// Nothing came within the time waited for.
    Quiet,
    /// The server's output ended: it exited, or closed its output.
    Ended,
}

/// How a server that was told to end went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exited {
    /// It ended by itself.
    pub exited: bool,
    /// It had to be killed.
    pub killed: bool,
}

/// A server's process and its two streams.
pub struct Conn {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<Line>,
}

impl Conn {
    /// Starts `command` with its output piped and its error discarded: what
    /// a server writes to standard error is not a message.
    pub fn spawn(command: &AgentCommand) -> Result<Self, AcpError> {
        let mut process = Command::new(&command.executable);
        process
            .args(&command.arguments)
            .envs(command.environment.iter())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        super::super::os_probe::configure_hidden_command(&mut process);
        let mut child = process
            .spawn()
            .map_err(|e| AcpError::Failed(format!("{} could not be started: {e}", command.client)))?;
        let stdin = child.stdin.take();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AcpError::Failed("the server gave no output".to_owned()))?;
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let parsed = serde_json::from_str::<Value>(&line).ok().filter(Value::is_object);
                let sent = sender.send(match parsed {
                    Some(value) => Line::Json(value),
                    None => Line::Other(line),
                });
                if sent.is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, stdin, lines })
    }

    /// The server's process id.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Writes one message.
    pub fn send(&mut self, message: &Value) -> Result<(), AcpError> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| AcpError::Failed("the server's input is closed".to_owned()))?;
        let mut line = message.to_string();
        line.push('\n');
        stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.flush())
            .map_err(|e| AcpError::Uncertain(format!("the order may not have left: {e}")))
    }

    /// The next line the server wrote, within `budget`.
    pub fn next(&mut self, budget: Duration) -> Next {
        match self.lines.recv_timeout(budget) {
            Ok(line) => Next::Line(line),
            Err(RecvTimeoutError::Timeout) => Next::Quiet,
            Err(RecvTimeoutError::Disconnected) => Next::Ended,
        }
    }

    /// Ends the server: its input is closed, which is how it is told to,
    /// and it is killed where it does not end by itself.
    pub fn end(mut self) -> Exited {
        drop(self.stdin.take());
        let deadline = Instant::now() + END_GRACE;
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return Exited { exited: true, killed: false },
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                _ => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    return Exited { exited: false, killed: true };
                }
            }
        }
    }
}

/// A JSON-RPC request, by the next id.
pub fn request(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

/// A JSON-RPC notification.
pub fn notification(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

/// The answer to a request the server sent.
pub fn response(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// The answer to a request this side cannot do.
pub fn refusal(id: &Value, words: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": words } })
}

/// What a server's error said: its message, and its code where it has one.
pub fn error_words(error: &Value) -> (Option<i64>, String) {
    let code = error["code"].as_i64();
    let message = error["message"]
        .as_str()
        .or_else(|| error["data"]["message"].as_str())
        .unwrap_or("the server gave no reason")
        .trim()
        .to_owned();
    (code, message)
}
