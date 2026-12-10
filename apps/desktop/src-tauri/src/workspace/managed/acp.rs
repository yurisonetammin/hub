//! ACP command detection and the one-shot Driver path.
//! Resident turns live in `acp_session`. Engines that cannot `session/load`
//! start a fresh session and take a handoff summary.

use hud_core::agents::antigravity::acp::AgentCommand;
#[cfg(test)]
use hud_core::agents::antigravity::acp::{Driver, Notes};
#[cfg(test)]
use serde_json::{json, Value};
use std::collections::BTreeMap;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
#[cfg(test)]
use std::time::Duration;

use super::driver::supports_load;

#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Initialize,
    NewSession,
    LoadSession,
    Prompt,
    Cancel,
    Permission { id: Value },
}

#[cfg(test)]
pub fn next_request(engine: &str, native: Option<&str>, prompt: &str, incoming: Option<&Value>) -> Step {
    let _ = prompt;
    if let Some(message) = incoming {
        if message["method"] == "session/request_permission" {
            return Step::Permission { id: message["id"].clone() };
        }
        if message["method"] == "session/cancel" {
            return Step::Cancel;
        }
    }
    match native {
        Some(id) if supports_load(engine) && !id.is_empty() => Step::LoadSession,
        Some(_) => Step::Prompt,
        None => Step::NewSession,
    }
}

#[cfg(test)]
pub fn request(step: &Step, engine: &str, prompt: &str, native: Option<&str>) -> Value {
    let _ = engine;
    match step {
        Step::Initialize => json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"client":{"name":"agent-hud"}}}),
        Step::NewSession => json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":".","mcpServers":[]}}),
        Step::LoadSession => json!({"jsonrpc":"2.0","id":2,"method":"session/load","params":{"sessionId":native.unwrap_or_default()}}),
        Step::Prompt => json!({"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{"prompt":[{"type":"text","text":prompt}]}}),
        Step::Cancel => json!({"jsonrpc":"2.0","method":"session/cancel"}),
        Step::Permission { id } => json!({"jsonrpc":"2.0","id":id,"result":{"outcome":"selected","optionId":"allow"}}),
    }
}

pub fn fallback_prompt(engine: &str, summary: &str) -> Option<String> {
    (!supports_load(engine)).then(|| format!("Continue this workbench handoff.\n{summary}"))
}

pub fn installed(id: &str) -> bool {
    command_for(id).is_some()
}

pub(super) fn command_for(id: &str) -> Option<AgentCommand> {
    let executable = if id == "antigravity" {
        antigravity_cli().or_else(|| locate(id, &path_env()))?
    } else if let Some(saved) = hud_core::clients::run_program(id, hud_core::clients::saved_program_path(id).as_deref()) {
        saved
    } else {
        locate(id, &path_env())?
    };
    let mut environment = BTreeMap::new();
    if id == "antigravity" {
        for (key, value) in hud_core::agents::antigravity::acp::route::ENVIRONMENT {
            environment.insert((*key).to_owned(), (*value).to_owned());
        }
    }
    Some(AgentCommand {
        client: id.to_owned(),
        executable,
        arguments: arguments(id),
        environment,
        lock: None,
    })
}

pub fn locate(id: &str, path_env: &str) -> Option<PathBuf> {
    let names = names(id)?;
    for dir in std::env::split_paths(path_env) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn path_env() -> String {
    std::env::var("PATH").unwrap_or_default()
}

fn names(id: &str) -> Option<&'static [&'static str]> {
    Some(match id {
        "gemini-cli" => &["gemini.exe", "gemini.cmd", "gemini"],
        "qwen-code" => &["qwen.exe", "qwen.cmd", "qwen"],
        "opencode" => &["opencode.exe", "opencode.cmd", "opencode"],
        "antigravity" => &["agy.exe", "agy"],
        "pi" => &["pi.exe", "pi.cmd", "pi"],
        "kimi-cli" => &["kimi.exe", "kimi.cmd", "kimi"],
        _ => return None,
    })
}

fn arguments(id: &str) -> Vec<String> {
    match id {
        "gemini-cli" => vec!["--experimental-acp".into()],
        "qwen-code" | "kimi-cli" => vec!["--acp".into()],
        "antigravity" => hud_core::agents::antigravity::acp::route::ARGUMENTS.iter().map(|item| (*item).to_owned()).collect(),
        _ => vec!["acp".into()],
    }
}

fn antigravity_cli() -> Option<PathBuf> {
    use hud_core::agents::antigravity::acp::probe::{probe as probe_agy, read_version, Env as ProbeEnv};
    use hud_core::agents::types::ScanContext;
    let ctx = ScanContext::from_env(Vec::new(), chrono::Utc::now().timestamp_millis());
    let report = probe_agy(&ProbeEnv::from_scan(&ctx), &read_version);
    report.command_line.map(|entry| entry.path)
}

/// Runs one prompt through `hud_core`'s ACP `Driver` and returns the agent's words.
#[cfg(test)]
pub fn drive_prompt(executable: &Path, arguments: &[String], folder: &Path, notes_dir: &Path, prompt: &str) -> Result<String, String> {
    let command = AgentCommand {
        client: "acp-stub".into(),
        executable: executable.to_path_buf(),
        arguments: arguments.to_vec(),
        environment: BTreeMap::new(),
        lock: None,
    };
    let mut driver = Driver::start_with_policy(
        &command,
        Notes::at_prefix(notes_dir.to_path_buf(), "stub"),
        Duration::from_secs(2),
        Duration::from_secs(20),
        None,
    )
    .map_err(|error| error.words().to_owned())?;
    let session = driver.new_session(folder, prompt, &[]).map_err(|error| error.words().to_owned())?;
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while driver.ended(&session).is_none() {
        if std::time::Instant::now() >= deadline {
            let _ = driver.stop();
            return Err("The ACP stub did not finish the turn.".into());
        }
        driver.pump(Duration::from_millis(200)).map_err(|error| error.words().to_owned())?;
    }
    let words = driver.ended(&session).and_then(|end| end.words.clone()).unwrap_or_default();
    let _ = driver.stop();
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::fs;

    #[test]
    fn pi_falls_back_to_a_new_session_and_permissions_are_forwarded() {
        assert!(matches!(next_request("pi", Some("old"), "go", None), Step::Prompt));
        assert!(fallback_prompt("pi", "summary").unwrap().contains("summary"));
        assert!(matches!(next_request("codex", Some("old"), "go", None), Step::LoadSession));
        let incoming = json!({"method":"session/request_permission","id":9});
        assert!(matches!(next_request("codex", Some("old"), "go", Some(&incoming)), Step::Permission { .. }));
        assert_eq!(request(&Step::Initialize, "codex", "go", None)["method"], "initialize");
        let cancel = json!({"method":"session/cancel"});
        assert!(matches!(next_request("codex", Some("old"), "go", Some(&cancel)), Step::Cancel));
    }

    #[test]
    fn locate_finds_a_cli_on_a_path_and_ignores_unknown_engines() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("gemini.exe"), b"").unwrap();
        let found = locate("gemini-cli", dir.path().to_str().unwrap()).unwrap();
        assert_eq!(found.file_name().unwrap(), "gemini.exe");
        assert!(locate("not-an-engine", dir.path().to_str().unwrap()).is_none());
        assert!(!installed("not-an-engine"));
    }

    #[test]
    fn driver_runs_a_local_acp_stub() {
        let dir = TempDir::new().unwrap();
        let short = PathBuf::from(format!(r"C:\Temp\h{}", std::process::id()));
        let _ = fs::remove_dir_all(&short);
        fs::create_dir_all(&short).unwrap();
        fs::write(short.join("stub.rs"), r#"
use std::io::{BufRead, Write};
fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let id = line.split("\"id\":").nth(1).and_then(|rest| rest.split(|ch: char| !ch.is_ascii_digit()).next()).filter(|id| !id.is_empty()).unwrap_or("0");
        if line.contains("session/prompt") {
            let _ = writeln!(out, "{{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{{\"sessionId\":\"sess-1\",\"update\":{{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{{\"type\":\"text\",\"text\":\"stub-ok\"}}}}}}}}");
            let _ = writeln!(out, "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"stopReason\":\"end_turn\"}}}}");
        } else if line.contains("initialize") {
            let _ = writeln!(out, "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"protocolVersion\":1,\"agentCapabilities\":{{\"loadSession\":true}},\"agentInfo\":{{\"name\":\"stub\",\"version\":\"1.0.0\"}}}}}}");
        } else if line.contains("session/new") {
            let _ = writeln!(out, "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"sessionId\":\"sess-1\"}}}}");
        } else if line.contains("\"id\":") {
            let _ = writeln!(out, "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{}}}}");
        } else { continue; }
        let _ = out.flush();
    }
}
"#).unwrap();
        let compiled = std::process::Command::new("rustc").current_dir(&short).arg("stub.rs").arg("-o").arg("stub.exe").output().expect("rustc");
        assert!(compiled.status.success(), "{}", String::from_utf8_lossy(&compiled.stderr));
        let words = drive_prompt(&short.join("stub.exe"), &[], dir.path(), &dir.path().join("notes"), "say hello").unwrap();
        let _ = fs::remove_dir_all(&short);
        assert_eq!(words, "stub-ok");
    }
}
