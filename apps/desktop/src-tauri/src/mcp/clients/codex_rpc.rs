use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write}, os::windows::process::CommandExt,
    path::Path, process::{Child, Command, Stdio},
    sync::mpsc, time::{Duration, Instant},
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const OUTPUT_LIMIT: u64 = 8 * 1024 * 1024;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
// Codex validates the transport even when a server is disabled. A complete
// entry also works in a fresh Codex home or over an existing HTTP entry.
const DISABLED_HUD_MCP: &str = r#"mcp_servers.agent-hud={command="cmd.exe",enabled=false}"#;

pub(super) enum RpcError {
    Rejected(String),
    Unavailable(String),
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self { Self::Rejected(error) | Self::Unavailable(error) => f.write_str(error) }
    }
}

pub(super) struct Rpc {
    child: Child,
    input: Option<mpsc::Sender<Vec<u8>>>,
    written: mpsc::Receiver<std::io::Result<()>>,
    responses: mpsc::Receiver<Value>,
    next_id: u64,
}

impl Rpc {
    pub fn open(executable: &Path, home: Option<&Path>) -> Result<Self, RpcError> {
        let mut command = Command::new(executable);
        command.args(["-c", DISABLED_HUD_MCP, "app-server", "--listen", "stdio://"]).creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        if let Some(home) = home { command.env("CODEX_HOME", home); }
        let mut child = command.spawn().map_err(|error| RpcError::Unavailable(format!("Could not open Codex app-server: {error}")))?;
        let mut stdin = child.stdin.take().expect("stdio set to piped");
        let stdout = child.stdout.take().expect("stdout set to piped");

        let (input, writes) = mpsc::channel::<Vec<u8>>();
        let (done, written) = mpsc::channel();
        std::thread::spawn(move || for bytes in writes {
            let result = stdin.write_all(&bytes).and_then(|()| stdin.flush());
            if done.send(result).is_err() { break; }
        });
        let (receive, responses) = mpsc::sync_channel(64);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = Vec::new();
            loop {
                line.clear();
                match reader.by_ref().take(OUTPUT_LIMIT + 1).read_until(b'\n', &mut line) {
                    Ok(bytes) if (1..=OUTPUT_LIMIT as usize).contains(&bytes) => {
                        if let Ok(message) = serde_json::from_slice::<Value>(&line) {
                            if message.get("id").is_some() && message.get("method").is_none() && receive.send(message).is_err() { break; }
                        }
                    }
                    _ => break,
                }
            }
        });
        let mut server = Self { child, input: Some(input), written, responses, next_id: 1 };
        server.request("initialize", json!({
            "clientInfo":{"name":"agent_hud","title":"Agent HUD","version":env!("CARGO_PKG_VERSION")},
            "capabilities":{"experimentalApi":true},
        }))?;
        server.post(json!({"method":"initialized"}), Instant::now() + REQUEST_TIMEOUT)?;
        Ok(server)
    }

    fn post(&self, payload: Value, deadline: Instant) -> Result<(), RpcError> {
        let mut bytes = serde_json::to_vec(&payload).map_err(|error| RpcError::Unavailable(error.to_string()))?;
        bytes.push(b'\n');
        self.input.as_ref().ok_or_else(closed)?.send(bytes).map_err(|_| closed())?;
        self.written.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| RpcError::Unavailable("Codex app-server write was unconfirmed.".into()))?
            .map_err(|_| closed())
    }

    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        let id = self.next_id;
        self.next_id += 1;
        let deadline = Instant::now() + REQUEST_TIMEOUT;
        self.post(json!({"id":id,"method":method,"params":params}), deadline)?;
        loop {
            let response = self.responses.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| RpcError::Unavailable("Codex app-server did not confirm its response.".into()))?;
            if response["id"] != id { continue; }
            if let Some(error) = response.get("error") {
                return Err(RpcError::Rejected(error["message"].as_str().unwrap_or("Codex rejected the request.").chars().take(300).collect()));
            }
            return response.get("result").filter(|value| value.is_object()).cloned()
                .ok_or_else(|| RpcError::Unavailable("Codex app-server returned an unrecognized response.".into()));
        }
    }

    pub fn finish(&mut self) {
        self.input.take();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) | Err(_) => return,
                Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            }
        }
    }
}

fn closed() -> RpcError { RpcError::Unavailable("Codex app-server connection closed.".into()) }

impl Drop for Rpc {
    fn drop(&mut self) {
        self.input.take();
        if !self.child.try_wait().is_ok_and(|status| status.is_some()) { let _ = self.child.kill(); }
        let _ = self.child.wait();
    }
}
