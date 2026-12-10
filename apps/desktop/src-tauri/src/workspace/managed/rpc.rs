use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

pub(super) struct Rpc {
    child: Child,
    input: ChildStdin,
    output: mpsc::Receiver<Value>,
    serial: u64,
    pid: u32,
}

impl Rpc {
    pub fn open(executable: &Path, cwd: &str, token: Option<&str>) -> Result<Self, String> {
        let mut command = Command::new(executable);
        if let Some(token) = token {
            let executable = std::env::current_exe().map_err(|err| err.to_string())?;
            let executable = serde_json::to_string(&executable).map_err(|err| err.to_string())?;
            command.args(["-c",&format!(r#"mcp_servers.agent-hud={{command={executable},args=["--mcp","--client","codex"],env={{AGENT_HUD_MANAGED_TOKEN="{token}"}},enabled=true}}"#)]);
        }
        command.args(["app-server", "--listen", "stdio://"]);
        let mut server = Self::spawn(&mut command, cwd, "Codex app-server")?;
        server.request("initialize",json!({"clientInfo":{"name":"agent_hud","title":"Agent HUD","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}))?;
        server.write(json!({"method":"initialized"}))?;
        Ok(server)
    }

    pub fn spawn(command: &mut Command, cwd: &str, label: &str) -> Result<Self, String> {
        let mut child = command
            .current_dir(cwd)
            .env_remove("GEMINI_API_KEY")
            .creation_flags(0x0800_0000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("Could not start {label}: {err}"))?;
        let pid = child.id();
        unsafe { hud_platform_win::process_job::assign(child.as_raw_handle() as _) };
        let input = child
            .stdin
            .take()
            .ok_or("The harness input was unavailable.")?;
        let stdout = child
            .stdout
            .take()
            .ok_or("The harness output was unavailable.")?;
        let (send, output) = mpsc::channel();
        std::thread::spawn(move || {
            let mut stream = BufReader::new(stdout);
            let mut line = Vec::new();
            loop {
                line.clear();
                match (&mut stream)
                    .take(16 * 1024 * 1024)
                    .read_until(b'\n', &mut line)
                {
                    Ok(0) | Err(_) => break,
                    _ if line.last() != Some(&b'\n') => break,
                    _ => {
                        if let Ok(value) = serde_json::from_slice(&line) {
                            if send.send(value).is_err() {
                                break;
                            }
                        }
                    }
                }
            }
        });
        Ok(Self {
            child,
            input,
            output,
            serial: 0,
            pid,
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn write(&mut self, message: Value) -> Result<(), String> {
        serde_json::to_writer(&mut self.input, &message).map_err(|err| err.to_string())?;
        self.input
            .write_all(b"\n")
            .and_then(|()| self.input.flush())
            .map_err(|err| err.to_string())
    }

    pub fn send(&mut self, method: &str, params: Value) -> Result<u64, String> {
        self.serial += 1;
        self.write(json!({"id":self.serial,"method":method,"params":params}))?;
        Ok(self.serial)
    }

    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.send(method, params)?;
        let deadline = Instant::now() + Duration::from_secs(35);
        while Instant::now() < deadline {
            let Some(reply) = self.receive(deadline.saturating_duration_since(Instant::now()))?
            else {
                break;
            };
            if reply["id"].as_u64() == Some(id) && reply["method"].is_null() {
                return result(reply);
            }
            if reply.get("method").is_some() && reply.get("id").is_some() {
                self.unsupported(&reply)?;
            }
        }
        Err(format!("Codex did not confirm {method}."))
    }

    pub fn receive(&self, timeout: Duration) -> Result<Option<Value>, String> {
        match self.output.recv_timeout(timeout) {
            Ok(value) => Ok(Some(value)),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(_) => Err("The managed harness disconnected.".into()),
        }
    }

    pub fn unsupported(&mut self, request: &Value) -> Result<(), String> {
        self.write(json!({"id":request["id"],"error":{"code":-32601,"message":"This request is unsupported by the Agent HUD workbench."}}))
    }
}

pub(super) fn result(reply: Value) -> Result<Value, String> {
    if let Some(error) = reply["error"]["message"].as_str() {
        return Err(error.chars().take(600).collect());
    }
    reply
        .get("result")
        .cloned()
        .ok_or_else(|| "Codex returned an invalid response.".into())
}

impl Drop for Rpc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
