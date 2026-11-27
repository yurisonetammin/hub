//! Stdio JSON-RPC client for `codex app-server --listen stdio://`
//! (`account/rateLimits/read` + `account/read`).
use super::account::interpret_app_server_result;
use crate::agents::types::AccountQuotaView;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const APP_SERVER_TIMEOUT: Duration = Duration::from_secs(8);
const GRACE_AFTER_LIMITS: Duration = Duration::from_secs(2);

/// Spawns `codex app-server --listen stdio://` for one `CODEX_HOME` and queries
/// live account rate limits with a strict timeout.
pub fn query_app_server_home(
    executable: &Path,
    codex_home: &Path,
    now_ms: i64,
) -> Option<AccountQuotaView> {
    let mut child = Command::new(executable)
        .args(["app-server", "--listen", "stdio://"])
        .env("CODEX_HOME", codex_home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;

    let (tx, rx) = mpsc::channel::<Value>();
    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if let Ok(val) = serde_json::from_str::<Value>(&line) {
                if tx.send(val).is_err() {
                    break;
                }
            }
        }
    });

    let init = json!({
        "id": 1,
        "method": "initialize",
        "params": { "clientInfo": { "name": "agent_hud", "title": "Agent HUD", "version": "0.1.0" } }
    });
    if write_json_line(&mut stdin, &init).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }

    let deadline = Instant::now() + APP_SERVER_TIMEOUT;
    let mut grace = deadline;
    let mut limits: Option<Value> = None;
    let mut refused: Option<String> = None;
    let mut account = Value::Null;
    let mut requires_openai_auth: Option<bool> = None;
    let mut answered_account = false;

    loop {
        let now = Instant::now();
        let wait_until = deadline.min(grace);
        if now >= wait_until {
            break;
        }
        let Ok(msg) = rx.recv_timeout(wait_until.saturating_duration_since(now)) else {
            break;
        };
        let Some(id) = msg["id"].as_u64() else {
            continue;
        };
        if msg["error"].is_object() {
            match id {
                3 => answered_account = true,
                2 => {
                    refused = Some(
                        msg["error"]["message"]
                            .as_str()
                            .unwrap_or("app-server error")
                            .to_owned(),
                    );
                    grace = Instant::now() + GRACE_AFTER_LIMITS;
                }
                _ => break,
            }
        } else if let Some(result) = msg.get("result") {
            match id {
                1 => {
                    let _ = write_json_line(&mut stdin, &json!({"method": "initialized"}));
                    let _ = write_json_line(
                        &mut stdin,
                        &json!({"id": 2, "method": "account/rateLimits/read"}),
                    );
                    let _ = write_json_line(
                        &mut stdin,
                        &json!({"id": 3, "method": "account/read", "params": {}}),
                    );
                }
                2 => {
                    limits = Some(result.clone());
                    grace = Instant::now() + GRACE_AFTER_LIMITS;
                }
                3 => {
                    account = result["account"].clone();
                    requires_openai_auth = result["requiresOpenaiAuth"].as_bool();
                    answered_account = true;
                }
                _ => {}
            }
        }
        if (limits.is_some() || refused.is_some()) && answered_account {
            break;
        }
    }

    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();

    interpret_app_server_result(
        codex_home,
        limits.as_ref(),
        &account,
        refused.as_deref(),
        requires_openai_auth,
        now_ms,
    )
}

fn write_json_line(stdin: &mut impl Write, value: &Value) -> std::io::Result<()> {
    let line = serde_json::to_string(value).unwrap_or_default();
    writeln!(stdin, "{line}")?;
    stdin.flush()
}

/// Locates `codex` executable on `PATH` (or common Windows/POSIX install paths).
pub fn find_codex_executable() -> Option<PathBuf> {
    let names = ["codex.exe", "codex.cmd", "codex"];
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}
