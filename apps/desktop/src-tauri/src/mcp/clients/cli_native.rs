use super::Outcome;
use crate::mcp::{journal::write_private_json, sender::plain_id};
use hud_core::{AgentKind, SessionStatus, SessionView};
use hud_platform_win::acl::{private_directory, private_file};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RECEIPT_TTL_MS: i64 = 120_000;

pub(crate) const CLIENTS: &[AgentKind] = &[
    AgentKind::MuseCode,
    AgentKind::PrimeAgent,
    AgentKind::GrokCli,
    AgentKind::Hermes,
    AgentKind::StepCode,
    AgentKind::CommandCode,
    AgentKind::Droid,
    AgentKind::Copilot,
    AgentKind::MiniMaxCode,
    AgentKind::OpenClaw,
];

pub fn supports(agent: AgentKind) -> bool {
    CLIENTS.contains(&agent)
}

pub(crate) fn validate_raw_id(agent: AgentKind, session: &str) -> Option<String> {
    let mut trimmed = session;
    for prefix in [
        format!("{}:", agent.cli_arg()),
        "muse:".into(),
        "prime:".into(),
        "grok:".into(),
        "step:".into(),
        "cmdc:".into(),
        "command:".into(),
        "minimax:".into(),
    ] {
        if let Some(rest) = trimmed.strip_prefix(&prefix) {
            trimmed = rest;
            break;
        }
    }
    plain_id(trimmed).then(|| trimmed.to_owned())
}

pub fn eligible(session: &SessionView) -> bool {
    session.source != hud_core::SessionSource::Process
        && supports(session.agent)
        && validate_raw_id(session.agent, &session.id).is_some()
}

pub(crate) fn receipt_path(data: &Path, agent: AgentKind, session: &str, id: &str) -> Option<PathBuf> {
    let raw = validate_raw_id(agent, session)?;
    plain_id(id).then(|| data.join("cli-native").join(agent.cli_arg()).join(raw).join(format!("{id}.json")))
}

pub fn send(data: &Path, target: &SessionView, id: &str, text: &str) -> Outcome {
    if !supports(target.agent) {
        return Outcome::failed("This client has no native CLI resume route.");
    }
    if target.agent == AgentKind::OpenClaw {
        return super::openclaw::send(data, target, id, text);
    }
    if target.status == SessionStatus::Running && target.agent != AgentKind::MuseCode {
        return Outcome::failed("Target CLI session is currently running; wait until idle or use an active plugin/ACP route.");
    }
    let Some(raw) = validate_raw_id(target.agent, &target.id) else {
        return Outcome::failed("The client session id is invalid.");
    };
    let Some((bins, args, stdin_text)) = build_cli_spec(target.agent, &raw, text) else {
        return Outcome::failed("No CLI command template is registered for this client.");
    };
    spawn_cli_delivery(data, target.agent, &raw, id, target.cwd.as_deref(), bins, &args, stdin_text)
}

fn build_cli_spec(agent: AgentKind, raw: &str, text: &str) -> Option<(&'static [&'static str], Vec<String>, Option<String>)> {
    let owned = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect::<Vec<String>>();
    match agent {
        AgentKind::MuseCode => Some((&["muse.exe", "muse.cmd", "muse-code.exe", "muse"], owned(&["session-message", "send", "--target", raw, "--json"]), Some(text.to_owned()))),
        AgentKind::GrokCli => Some((&["grok.exe", "grok.cmd", "grok"], owned(&["-r", raw, "-p", text, "--output-format", "json"]), None)),
        AgentKind::Hermes => Some((&["hermes.exe", "hermes"], owned(&["--resume", raw, "-z", text]), None)),
        AgentKind::StepCode => Some((&["step.exe", "step-code.exe", "step"], owned(&["--session-id", raw, "-p", text, "--mode", "json"]), None)),
        AgentKind::CommandCode => Some((&["cmdc.exe", "command-code.exe", "cmdc"], owned(&["--resume", raw, "-p", text]), None)),
        AgentKind::Droid => Some((&["droid.exe", "droid"], owned(&["--resume", raw, "-p", text]), None)),
        AgentKind::Copilot => Some((&["copilot.exe", "copilot"], owned(&["--resume", raw, "-p", text]), None)),
        AgentKind::MiniMaxCode => Some((&["minimax-code.exe", "minimax-code"], owned(&["--resume", raw, "-p", text]), None)),
        AgentKind::PrimeAgent => Some((&["prime-agent.exe", "prime-agent.cmd", "prime-agent"], owned(&["--resume", raw, "-p", text]), None)),
        _ => None,
    }
}

pub(crate) fn spawn_cli_delivery(
    data: &Path,
    agent: AgentKind,
    raw: &str,
    id: &str,
    cwd: Option<&str>,
    bins: &[&str],
    args: &[String],
    stdin_text: Option<String>,
) -> Outcome {
    let wsl_cwd = cwd.and_then(parse_wsl_cwd);
    let exe = if wsl_cwd.is_some() {
        None
    } else {
        let found = resolve_cli_program(agent, bins);
        if found.is_none() {
            return Outcome::failed(format!("{} CLI executable was not found on this machine.", agent.label()));
        }
        found
    };
    let dir = data.join("cli-native").join(agent.cli_arg()).join(raw);
    let file_name = format!("{id}.json");
    let now = chrono::Utc::now().timestamp_millis();
    if let Err(err) = (|| {
        private_directory(&data.join("cli-native"))?;
        private_directory(&data.join("cli-native").join(agent.cli_arg()))?;
        private_directory(&dir)?;
        write_private_json(&dir, &file_name, &json!({ "id": id, "at": now, "expiresAt": now + RECEIPT_TTL_MS }))
    })() {
        return Outcome::failed(err);
    }

    let id_owned = id.to_owned();
    let args_owned = args.to_vec();
    let linux_bin = bins.last().copied().unwrap_or(agent.cli_arg()).trim_end_matches(".exe").trim_end_matches(".cmd").to_owned();
    let cwd_owned = cwd.map(str::to_owned);
    std::thread::spawn(move || {
        let mut cmd = if let Some((distro, linux_dir)) = wsl_cwd {
            let mut c = Command::new("wsl.exe");
            if let Some(d) = distro {
                c.args(["-d", &d]);
            }
            if let Some(dir_arg) = linux_dir {
                c.args(["--cd", &dir_arg]);
            }
            c.arg("--").arg(&linux_bin).args(&args_owned);
            c
        } else {
            let mut c = Command::new(exe.expect("resolved exe"));
            c.args(&args_owned);
            if let Some(d) = cwd_owned.as_deref().filter(|p| Path::new(p).is_dir()) {
                c.current_dir(d);
            }
            c
        };
        cmd.creation_flags(CREATE_NO_WINDOW).stdout(Stdio::piped()).stderr(Stdio::piped())
            .stdin(if stdin_text.is_some() { Stdio::piped() } else { Stdio::null() });
        let receipt = match cmd.spawn() {
            Ok(mut child) => {
                if let Some(body) = stdin_text {
                    if let Some(mut stdin) = child.stdin.take() {
                        let _ = stdin.write_all(body.as_bytes());
                    }
                }
                match child.wait_with_output() {
                    Ok(out) if out.status.success() => json!({ "id": id_owned, "startedAt": chrono::Utc::now().timestamp_millis() }),
                    Ok(out) => {
                        let err = String::from_utf8_lossy(&out.stderr).trim().chars().take(240).collect::<String>();
                        json!({ "id": id_owned, "refused": if err.is_empty() { format!("CLI exited with {}", out.status) } else { err } })
                    }
                    Err(e) => json!({ "id": id_owned, "refused": e.to_string() }),
                }
            }
            Err(e) => json!({ "id": id_owned, "refused": e.to_string() }),
        };
        let _ = write_private_json(&dir, &file_name, &receipt);
    });
    Outcome { reason: Some("Dispatched via CLI native resume/message command.".into()), ..Outcome::success("queued") }
}

fn resolve_cli_program(agent: AgentKind, names: &[&str]) -> Option<PathBuf> {
    if let Some(path) = super::start_program(agent.cli_arg()) {
        return Some(path);
    }
    let path_env = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path_env) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn parse_wsl_cwd(cwd: &str) -> Option<(Option<String>, Option<String>)> {
    if cwd.starts_with('/') {
        return Some((None, Some(cwd.to_owned())));
    }
    let rest = cwd.strip_prefix(r"\\wsl.localhost\").or_else(|| cwd.strip_prefix(r"\\wsl$\"))?;
    let mut parts = rest.splitn(2, '\\');
    let distro = parts.next().filter(|d| !d.is_empty()).map(str::to_owned)?;
    let tail = parts.next().unwrap_or("");
    let linux = if tail.is_empty() { "/".to_owned() } else { format!("/{}", tail.replace('\\', "/")) };
    Some((Some(distro), Some(linux)))
}

pub fn queue_result(data: &Path, agent: AgentKind, session: &str, id: &str) -> Option<Outcome> {
    let path = receipt_path(data, agent, session, id)?;
    if !path.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    private_file(&path, false).ok()?.take(64 * 1024).read_to_end(&mut bytes).ok()?;
    let row: Value = serde_json::from_slice(&bytes).ok()?;
    if row["startedAt"].is_number() {
        return Some(Outcome::success("started"));
    }
    if let Some(reason) = row["refused"].as_str() {
        return Some(Outcome::failed(reason));
    }
    let now = chrono::Utc::now().timestamp_millis();
    if row["expiresAt"].as_i64().is_some_and(|exp| now >= exp) {
        return Some(Outcome::uncertain("CLI native delivery did not confirm completion before timeout."));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_specs_and_parses_wsl_paths() {
        let (_, grok_args, grok_in) = build_cli_spec(AgentKind::GrokCli, "abc", "hello").unwrap();
        assert_eq!(grok_args, vec!["-r", "abc", "-p", "hello", "--output-format", "json"]);
        assert!(grok_in.is_none());
        let (_, muse_args, muse_in) = build_cli_spec(AgentKind::MuseCode, "m1", "body").unwrap();
        assert_eq!(muse_args, vec!["session-message", "send", "--target", "m1", "--json"]);
        assert_eq!(muse_in.as_deref(), Some("body"));
        assert_eq!(parse_wsl_cwd("/home/u/repo"), Some((None, Some("/home/u/repo".into()))));
        assert_eq!(parse_wsl_cwd(r"\\wsl.localhost\Ubuntu-24.04\home\u\repo"), Some((Some("Ubuntu-24.04".into()), Some("/home/u/repo".into()))));
        assert_eq!(parse_wsl_cwd(r"E:\repo"), None);
    }

    #[test]
    fn busy_session_refuses_resume_except_muse_live_message() {
        let temp = crate::test_support::TempDir::new().unwrap();
        let data = temp.path().join("mcp");
        let busy = SessionView::new_base(
            "grok_cli:s1".into(), AgentKind::GrokCli, "Grok".into(), None, None,
            SessionStatus::Running, String::new(), hud_core::SessionSource::LogWatcher, 0,
        );
        let outcome = send(&data, &busy, "m-1", "hi");
        assert_eq!(outcome.state, "failed");
        assert!(outcome.reason.unwrap().contains("running"));
    }
}
