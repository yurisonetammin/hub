//! Keeps one ACP `Driver` for a managed chat and forwards permission asks.

use super::{acp, resident::{self, Deferred}, Control};
use crate::workspace::store::Store;
use hud_core::agents::antigravity::acp::Driver;
use serde_json::json;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

pub(super) struct Live {
    driver: Driver,
    native: Option<String>,
    cwd: PathBuf,
    engine: String,
}

pub(super) fn open(store: &Store, engine: &str, cwd: &str, native: Option<String>, controls: &Receiver<Control>, deferred: &Deferred) -> Result<Live, String> {
    resident::poll_open(controls, deferred)?;
    let command = acp::command_for(engine).ok_or_else(|| format!("{engine} CLI was not found."))?;
    let notes = store.0.parent().ok_or("The workbench data folder is unavailable.")?.join("acp-sessions");
    let oldest = (engine == "antigravity").then_some(hud_core::agents::antigravity::acp::route::OLDEST);
    let driver = Driver::start_with_policy(&command, hud_core::agents::antigravity::acp::Notes::at_prefix(notes, engine), Duration::from_secs(2), Duration::from_secs(120), oldest)
        .map_err(|error| error.words().to_owned())?;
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
    loop {
        for control in controls.try_iter() {
            match control {
                Control::Evict => return Err(super::EVICTED.into()),
                Control::Stop => { live.driver.cancel(&session); }
                Control::Decide { token, accept, body: _ } => decide(live, &token, accept)?,
                other => resident::hold(deferred, other),
            }
        }
        if let Some(ask) = live.driver.asks().first() {
            let kind = if ask.question { "question" } else { "permissions" };
            store.chat_state(chat, "approval", None, Some(&json!({
                "token": ask.id.to_string(),
                "description": format!("{}\n{}", ask.title, ask.input),
                "allow": true,
                "kind": kind,
                "high_risk": crate::workspace::permissions::high_risk(&ask.title),
            })))?;
        }
        if let Some(end) = live.driver.ended(&session).cloned() {
            if let Some(words) = end.words.as_deref().filter(|words| !words.is_empty()) {
                store.chat_rich(chat, &format!("{request}:acp"), "assistant", words, "text", None, false)?;
            }
            return match end.error {
                Some(error) => Ok(("failed", Some(error))),
                None if end.stop.as_deref() == Some("cancelled") => Ok(("interrupted", None)),
                None => Ok(("idle", None)),
            };
        }
        if started.elapsed() > Duration::from_secs(15 * 60) {
            return Err("The ACP turn did not finish.".into());
        }
        live.driver.pump(Duration::from_millis(150)).map_err(|error| error.words().to_owned())?;
    }
}

fn fresh(live: &mut Live, store: &Store, chat: &str, prompt: &str) -> Result<String, String> {
    let id = live.driver.new_session(&live.cwd, prompt, &[]).map_err(|error| error.words().to_owned())?;
    if live.native.is_none() {
        store.bind_chat(chat, &id)?;
    }
    live.native = Some(id.clone());
    Ok(id)
}

fn decide(live: &mut Live, token: &str, accept: bool) -> Result<(), String> {
    let id: u64 = token.parse().map_err(|_| "The approval token is not an ACP request.".to_owned())?;
    let option = if accept {
        live.driver.asks().iter().find(|ask| ask.id == id).and_then(|ask| {
            ask.options.iter().find(|(_, kind)| kind.contains("allow")).or_else(|| ask.options.first()).map(|(option, _)| option.clone())
        })
    } else {
        None
    };
    live.driver.answer(id, option.as_deref()).map_err(|error| error.words().to_owned())
}
