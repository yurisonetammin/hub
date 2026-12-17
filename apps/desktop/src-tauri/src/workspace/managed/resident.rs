//! Keeps one Codex or Claude process for a chat. The next turn reuses it.
//! Steer calls turn/steer when that turn is live, otherwise the text waits
//! in chat_queue. Fifteen idle minutes closes the process.

use super::{acp_session, claude, codex, Control};
use std::path::Path;
use crate::workspace::store::{Chat, Store};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(super) type Deferred = Mutex<VecDeque<Control>>;
const IDLE: Duration = Duration::from_secs(15 * 60);

pub(super) fn steer_route(supported: bool, active_turn: bool, sent: bool) -> &'static str {
    if supported && active_turn && sent { "turn/steer" } else { "queue" }
}

pub(super) fn needs_token_rebuild(has_token: bool, task: Option<&str>) -> bool {
    !has_token && task.is_some()
}

pub(super) fn wait_until(done: &AtomicBool) {
    let start = Instant::now();
    while !done.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(super) struct MarkDone(pub Arc<AtomicBool>);

impl Drop for MarkDone {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

pub(super) fn hold(deferred: &Deferred, control: Control) {
    if let Ok(mut queue) = deferred.lock() {
        queue.push_back(control);
    }
}

pub(super) fn poll_open(controls: &Receiver<Control>, deferred: &Deferred) -> Result<(), String> {
    for control in controls.try_iter() {
        match control {
            Control::Evict => return Err(super::EVICTED.into()),
            Control::Stop => return Err("interrupted-before-start".into()),
            other => hold(deferred, other),
        }
    }
    Ok(())
}

enum Warm {
    Codex(codex::Session),
    Claude(claude::Session),
    Acp(Box<acp_session::Live>),
}

impl Warm {
    fn pid(&self) -> u32 {
        match self {
            Warm::Codex(session) => session.server.pid(),
            Warm::Claude(session) => session.pipe.pid(),
            Warm::Acp(session) => acp_session::pid(session),
        }
    }

    fn turn(&mut self, store: &Store, chat: &str, request: &str, text: &str, controls: &Receiver<Control>, deferred: &Deferred) -> Result<(&'static str, Option<String>), String> {
        match self {
            Warm::Codex(session) => codex::turn(session, store, chat, request, text, controls, deferred),
            Warm::Claude(session) => claude::turn(session, store, chat, request, text, controls, deferred),
            Warm::Acp(session) => acp_session::turn(session, store, chat, request, text, controls, deferred),
        }
    }
}

pub(super) fn serve(
    store: Store,
    pid: Arc<AtomicU32>,
    chat: String,
    entry: Chat,
    mut request: String,
    mut prompt: String,
    controls: Receiver<Control>,
    token: Option<String>,
    mut task: Option<String>,
) {
    if let Some(extra) = entry.system_prompt.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
        prompt = format!("{extra}\n\n{prompt}");
    }
    let deferred = Deferred::default();
    let mut warm = match open(&store, &chat, &entry, token.as_deref(), &controls, &deferred, &pid) {
        Ok(warm) => warm,
        Err(error) => {
            finish_open_error(&store, &chat, &request, task.as_deref(), &error);
            return;
        }
    };
    pid.store(warm.pid(), Ordering::SeqCst);
    let mut seq = crate::workspace::checkpoint::next_seq(&store, &chat);
    loop {
        if let Ok(commit) = crate::workspace::checkpoint::snapshot(Path::new(&entry.cwd), &chat, seq) {
            let _ = crate::workspace::checkpoint::remember(&store, &chat, seq, &commit);
        }
        let result = warm.turn(&store, &chat, &request, &prompt, &controls, &deferred);
        let terminated = result.as_ref().is_err_and(|error| closed(error));
        let (state, detail) = result.unwrap_or_else(|error| (if terminated { "interrupted" } else { "failed" }, Some(error)));
        // Retire the turn before checkpoint I/O, including timeout and disconnect paths.
        finish_attention(&store, &chat, &request, state, detail.as_deref());
        let after = seq.saturating_add(1);
        if let Ok(commit) = crate::workspace::checkpoint::snapshot(Path::new(&entry.cwd), &chat, after) {
            let _ = crate::workspace::checkpoint::remember(&store, &chat, after, &commit);
        }
        seq = seq.saturating_add(2);
        settle(&store, &chat, &request, task.as_deref(), state, detail);
        if terminated { break; }
        let Some((next_request, next_prompt, next_task)) = next_turn(&store, &chat, &controls, &deferred) else { break };
        request = next_request;
        prompt = next_prompt;
        task = next_task;
    }
}

fn open(store: &Store, chat: &str, entry: &Chat, token: Option<&str>, controls: &Receiver<Control>, deferred: &Deferred, pid: &AtomicU32) -> Result<Warm, String> {
    match entry.engine.as_str() {
        "claude-code" => Ok(Warm::Claude(claude::open(store, chat, entry, token, controls, deferred, pid)?)),
        "codex" => Ok(Warm::Codex(codex::open(store, chat, entry, token, controls, deferred, pid)?)),
        engine => Ok(Warm::Acp(Box::new(acp_session::open(store, engine, &entry.cwd, entry.native.clone(), token, controls, deferred)?))),
    }
}

enum Idle { Turn(String, String, Option<String>), Exit, Again }

fn next_turn(store: &Store, chat: &str, controls: &Receiver<Control>, deferred: &Deferred) -> Option<(String, String, Option<String>)> {
    loop {
        if let Some(control) = deferred.lock().ok().and_then(|mut queue| queue.pop_front()) {
            match queued_control(store, chat, control) {
                Idle::Turn(request, text, task) => return Some((request, text, task)),
                Idle::Exit => return None,
                Idle::Again => continue,
            }
        }
        if let Ok(Some(next)) = store.pop_queue(chat) {
            if store.reserve_chat_prompt(chat, &next.request, &next.text, None).ok() == Some(true) {
                return Some((next.request, next.text, None));
            }
            continue;
        }
        match controls.recv_timeout(IDLE) {
            Ok(control) => match queued_control(store, chat, control) {
                Idle::Turn(request, text, task) => return Some((request, text, task)),
                Idle::Exit => return None,
                Idle::Again => {}
            },
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

fn queued_control(store: &Store, chat: &str, control: Control) -> Idle {
    match control {
        Control::Turn { request, text, task } => Idle::Turn(request, text, task),
        Control::Steer { request, text } => {
            let _ = store.enqueue(chat, &request, &text, "steer");
            Idle::Again
        }
        Control::Evict => Idle::Exit,
        Control::Wake | Control::Stop => Idle::Again,
        Control::Decide { receipt, .. } => {
            if let Some(receipt) = receipt { let _ = receipt.send(super::DecideReceipt::Rejected); }
            Idle::Again
        }
    }
}

fn closed(error: &str) -> bool {
    error == super::EVICTED || error.contains("disconnected")
}

fn finish_open_error(store: &Store, chat: &str, request: &str, task: Option<&str>, error: &str) {
    let status = if error == super::EVICTED || error == "interrupted-before-start" { "interrupted" } else { "failed" };
    finish_attention(store, chat, request, status, Some(error));
    settle(store, chat, request, task, status, Some(error.to_owned()));
}

fn finish_attention(store: &Store, chat: &str, request: &str, state: &str, detail: Option<&str>) {
    crate::hud_attention::withdraw(chat, request);
    let info = store.attention_info(chat, request, detail);
    // Only the return from a specific driver turn can map idle to a success.
    let outcome = if state == "idle" { "completed" } else { state };
    crate::hud_attention::note_turn_end(chat, request, outcome, info);
}

fn settle(store: &Store, chat: &str, request: &str, task: Option<&str>, state: &str, detail: Option<String>) {
    if let Some(task_id) = task {
        if let Err(error) = store.finish_managed_task(task_id, chat, request, state, detail.as_deref()) {
            tracing::warn!(%error, "Could not save the managed task outcome");
        }
    }
    let _ = store.chat_state(chat, state, detail.as_deref(), None);
}

#[cfg(test)]
mod tests {
    use super::steer_route;

    #[test]
    fn steer_uses_the_live_turn_or_falls_back_to_the_queue() {
        assert_eq!(steer_route(true, true, true), "turn/steer");
        assert_eq!(steer_route(true, false, true), "queue");
        assert_eq!(steer_route(true, true, false), "queue");
        assert_eq!(steer_route(false, true, true), "queue");
    }

    #[test]
    fn a_group_task_rebuilds_a_resident_without_a_token() {
        assert!(super::needs_token_rebuild(false, Some("task")));
        assert!(!super::needs_token_rebuild(true, Some("task")));
        assert!(!super::needs_token_rebuild(false, None));
    }

    #[test]
    fn a_reused_turn_keeps_the_group_task() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let store = crate::workspace::store::Store::initialize(dir.path().join("workspace.sqlite")).unwrap();
        let idle = super::queued_control(&store, "missing", super::Control::Turn {
            request: "req".into(),
            text: "hello".into(),
            task: Some("task-9".into()),
        });
        match idle {
            super::Idle::Turn(request, text, task) => {
                assert_eq!(request, "req");
                assert_eq!(text, "hello");
                assert_eq!(task.as_deref(), Some("task-9"));
            }
            _ => panic!("the reused turn dropped its task"),
        }
    }
}
