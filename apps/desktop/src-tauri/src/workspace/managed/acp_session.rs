//! Keeps one ACP `Driver` for a managed chat and forwards permission asks.

use super::{acp, resident::{self, Deferred}, Control};
use crate::workspace::{permissions, store::Store};
use hud_core::agents::antigravity::acp::Driver;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

pub(super) struct Live {
    driver: Driver,
    native: Option<String>,
    cwd: PathBuf,
    engine: String,
}

pub(super) fn open(store: &Store, engine: &str, cwd: &str, native: Option<String>, token: Option<&str>, controls: &Receiver<Control>, deferred: &Deferred) -> Result<Live, String> {
    resident::poll_open(controls, deferred)?;
    let command = acp::command_for(engine).ok_or_else(|| format!("{engine} CLI was not found."))?;
    let notes = store.0.parent().ok_or("The workbench data folder is unavailable.")?.join("acp-sessions");
    let oldest = (engine == "antigravity").then_some(hud_core::agents::antigravity::acp::route::OLDEST);
    let mut driver = Driver::start_with_policy(&command, hud_core::agents::antigravity::acp::Notes::at_prefix(notes, engine), Duration::from_secs(2), Duration::from_secs(120), oldest)
        .map_err(|error| error.words().to_owned())?;
    if let Some(token) = token.filter(|token| !token.is_empty()) {
        driver.set_mcp_servers(mcp_servers(token));
    }
    Ok(Live { driver, native, cwd: PathBuf::from(cwd), engine: engine.to_owned() })
}

pub(super) fn pid(live: &Live) -> u32 {
    live.driver.pid()
}

pub(super) fn turn(live: &mut Live, store: &Store, chat: &str, request: &str, text: &str, controls: &Receiver<Control>, deferred: &Deferred) -> Result<(&'static str, Option<String>), String> {
    let prompt = if live.native.is_some() && !super::driver::supports_load(&live.engine) {
        acp::fallback_prompt(&live.engine, text).unwrap_or_else(|| text.to_owned())
    } else {
        text.to_owned()
    };
    let session = match live.native.clone() {
        Some(native) => match live.driver.send(&native, &prompt, &[]) {
            Ok(_) => native,
            Err(_error) if !super::driver::supports_load(&live.engine) => fresh(live, store, chat, &prompt)?,
            Err(error) => return Err(error.words().to_owned()),
        },
        None => fresh(live, store, chat, &prompt)?,
    };
    let started = Instant::now();
    let mut published = None;
    let mut streamed = false;
    loop {
        for control in controls.try_iter() {
            match control {
                Control::Evict => return Err(super::EVICTED.into()),
                Control::Stop => { live.driver.cancel(&session); }
                Control::Decide { token, accept, body, receipt } => {
                    let ask = live.driver.asks().iter().find(|ask| ask.id.to_string() == token && ask.session == session).cloned();
                    let Some(ask) = ask else {
                        if let Some(receipt) = receipt { let _ = receipt.send(super::DecideReceipt::Rejected); }
                        continue;
                    };
                    decide(live, &token, accept, body.as_ref())?;
                    permissions::record(store, chat, &token, shell_command(&ask), &format!("{}\n{}", ask.title, ask.input), accept, body.as_ref())?;
                    if published.as_deref() == Some(token.as_str()) { published = None; }
                    store.chat_state(chat, "running", None, None)?;
                    if let Some(receipt) = receipt { let _ = receipt.send(super::DecideReceipt::Written); }
                }
                other => resident::hold(deferred, other),
            }
        }
        streamed |= stream_updates(live, store, chat, request, &session)?;
        if let Some(ask) = live.driver.asks().iter().find(|ask| ask.session == session) {
            let token = ask.id.to_string();
            let description = format!("{}\n{}", ask.title, ask.input);
            let question = ask.question;
            let command = shell_command(ask);
            let remember = permissions::scope_allowed(command, &description);
            if published.as_deref() != Some(token.as_str()) && permissions::auto(store, chat, command, &description) {
                let option = ask.options.iter().find(|(_, kind)| kind == "allow_once").map(|(id, _)| id.clone());
                live.driver.answer_with(ask.id, option.as_deref(), None).map_err(|error| error.words().to_owned())?;
                permissions::record(store, chat, &token, None, &description, true, Some(&json!({"remember":"auto"})))?;
            } else {
                publish_approval(store, chat, &mut published, &token, &description, question, remember)?;
            }
        } else if published.take().is_some() {
            store.chat_state(chat, "running", None, None)?;
        }
        if !live.driver.turn_running(&session) {
            if let Some(end) = live.driver.ended(&session).cloned() {
                if !streamed {
                    if let Some(words) = end.words.as_deref().filter(|words| !words.is_empty()) {
                        store.chat_rich(chat, &format!("{request}:acp"), "assistant", words, "text", None, false)?;
                    }
                }
                return match end.error {
                    Some(error) => Ok(("failed", Some(error))),
                    None if end.stop.as_deref() == Some("cancelled") => Ok(("interrupted", None)),
                    None => Ok(("idle", None)),
                };
            }
        }
        if started.elapsed() > Duration::from_secs(15 * 60) {
            return Err("The ACP turn did not finish.".into());
        }
        live.driver.pump(Duration::from_millis(150)).map_err(|error| error.words().to_owned())?;
    }
}

fn stream_updates(live: &mut Live, store: &Store, chat: &str, request: &str, session: &str) -> Result<bool, String> {
    let mut any = false;
    for piece in live.driver.drain_updates() {
        if piece.session != session || piece.text.is_empty() { continue; }
        any = true;
        let append = piece.role != "tool";
        store.chat_rich(chat, &format!("{request}:{}", piece.key), &piece.role, &piece.text, &piece.kind, None, append)?;
    }
    Ok(any)
}

pub(super) fn publish_approval(store: &Store, chat: &str, published: &mut Option<String>, token: &str, description: &str, question: bool, remember: bool) -> Result<bool, String> {
    if published.as_deref() == Some(token) { return Ok(false); }
    *published = Some(token.to_owned());
    store.chat_state(chat, "approval", None, Some(&json!({
        "token": token,
        "description": description,
        "allow": true,
        "kind": if question { "question" } else { "command" },
        "high_risk": permissions::high_risk(description),
        "remember": remember,
    })))?;
    Ok(true)
}

fn shell_command(ask: &hud_core::agents::antigravity::acp::Ask) -> Option<&str> {
    (!ask.question && ask.kind.as_deref() == Some("execute") && ask.input["cwd"].is_null() && ask.options.iter().any(|(_, kind)| kind == "allow_once"))
        .then(|| ask.input["command"].as_str()).flatten()
}

fn fresh(live: &mut Live, store: &Store, chat: &str, prompt: &str) -> Result<String, String> {
    let id = live.driver.new_session(&live.cwd, prompt, &[]).map_err(|error| error.words().to_owned())?;
    if live.native.is_none() { store.bind_chat(chat, &id)?; }
    live.native = Some(id.clone());
    Ok(id)
}

fn decide(live: &mut Live, token: &str, accept: bool, body: Option<&Value>) -> Result<(), String> {
    let id: u64 = token.parse().map_err(|_| "The approval token is not an ACP request.".to_owned())?;
    let waiting = live.driver.asks().iter().find(|ask| ask.id == id).cloned();
    let option = if accept {
        waiting.as_ref().and_then(|ask| preferred_option(ask, body))
    } else {
        None
    };
    let forwarded = body.filter(|_| waiting.as_ref().is_some_and(|ask| ask.question));
    live.driver.answer_with(id, option.as_deref(), forwarded).map_err(|error| error.words().to_owned())
}

fn preferred_option(ask: &hud_core::agents::antigravity::acp::Ask, body: Option<&Value>) -> Option<String> {
    let text = body.and_then(|body| body["answers"]["text"].as_str()).unwrap_or("");
    ask.options.iter().find(|(option, kind)| !text.is_empty() && (option == text || kind == text))
        .or_else(|| ask.options.iter().find(|(_, kind)| kind == "allow_once" || kind == "allow"))
        .or_else(|| ask.question.then(|| ask.options.first()).flatten())
        .map(|(option, _)| option.clone())
}

pub(super) fn mcp_servers(token: &str) -> Value {
    let command = std::env::current_exe().map(|path| path.to_string_lossy().into_owned()).unwrap_or_default();
    json!([{
        "name": "agent-hud",
        "command": command,
        "args": ["--mcp", "--client", "acp"],
        "env": [{"name": "AGENT_HUD_MANAGED_TOKEN", "value": token}]
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_is_published_once_and_decide_returns_to_running() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let store = Store::initialize(dir.path().join("ws.sqlite")).unwrap();
        let room = store.open_project(dir.path(), "Main").unwrap();
        let chat = store.create_chat(&room, "Pi", dir.path().to_str().unwrap(), "pi").unwrap();
        store.chat_state(&chat, "running", None, None).unwrap();
        let mut published = None;
        assert!(publish_approval(&store, &chat, &mut published, "7", "run tests", true, false).unwrap());
        assert!(!publish_approval(&store, &chat, &mut published, "7", "run tests", true, false).unwrap());
        assert_eq!(store.chat_snapshot(&chat).unwrap()["status"], "approval");
        store.chat_state(&chat, "running", None, None).unwrap();
        assert_eq!(store.chat_snapshot(&chat).unwrap()["status"], "running");
        assert_eq!(store.chat_snapshot(&chat).unwrap()["approval"], serde_json::Value::Null);
    }

    #[test]
    fn mcp_servers_carry_the_workspace_token() {
        let servers = mcp_servers("token-1");
        assert_eq!(servers[0]["env"][0]["name"], "AGENT_HUD_MANAGED_TOKEN");
        assert_eq!(servers[0]["env"][0]["value"], "token-1");
        assert_eq!(servers[0]["args"][0], "--mcp");
        assert_eq!(servers[0]["args"][2], "acp");
    }
}
