mod acp;
mod acp_session;
mod actor;
mod claude;
mod codex;
mod driver;
mod mcp_merge;
mod resident;
mod rpc;

pub(super) use acp::{fallback_prompt, installed};
pub(super) use driver::engines;

use super::{bounded, canonical_id, git, Store};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc, Arc, Mutex,
    },
};
use uuid::Uuid;

pub(super) const EVICTED: &str = "evicted";

#[derive(Clone, Default)]
pub(super) struct Service(Arc<Mutex<HashMap<String, Running>>>);

struct Running {
    sender: mpsc::Sender<Control>,
    token: Option<String>,
    pid: Arc<AtomicU32>,
    generation: String,
    done: Arc<AtomicBool>,
}

pub(super) enum DecideReceipt { Written, Rejected, #[allow(dead_code)] Unknown }

pub(super) enum Control {
    Stop,
    Decide { token: String, accept: bool, body: Option<Value>, receipt: Option<std::sync::mpsc::Sender<DecideReceipt>> },
    Turn { request: String, text: String, task: Option<String> },
    Steer { request: String, text: String },
    Wake,
    Evict,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    List {
        room: String,
    },
    Create {
        room: String,
        name: String,
        cwd: Option<String>,
        engine: Option<String>,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        reasoning: Option<String>,
        #[serde(default)]
        sandbox: Option<String>,
        #[serde(default)]
        approval: Option<String>,
    },
    Snapshot {
        chat: String,
    },
    Send {
        chat: String,
        request: String,
        text: String,
        #[serde(default)]
        attachments: Vec<String>,
    },
    Stop {
        chat: String,
    },
    Steer {
        chat: String,
        request: String,
        text: String,
    },
    Queue {
        chat: String,
        request: String,
        text: String,
    },
    CancelQueued {
        chat: String,
        id: String,
    },
    Approval { chat: String, token: String, accept: bool, remember: Option<String>, reason: Option<String> },
    AnswerQuestion { chat: String, token: String, answers: Value },
    DecidePlan { chat: String, token: String, accept: bool, #[serde(default)] feedback: Option<String> },
    AnswerElicitation { chat: String, token: String, action: String, #[serde(default)] content: Option<Value> },
    GrantPermissions { chat: String, token: String, permissions: Value, scope: String },
    UpdatePrefs { chat: String, #[serde(default)] model: Option<String>, #[serde(default)] reasoning: Option<String>, #[serde(default)] sandbox: Option<String>, #[serde(default)] approval: Option<String> },
}

impl Service {
    pub fn command(&self, store: &Store, action: Action) -> Result<Value, String> {
        let chat = match action {
            Action::List { room } => return Ok(json!(store.chats(&room)?)),
            Action::Create {
                room,
                name,
                cwd,
                engine,
                model,
                reasoning,
                sandbox,
                approval,
            } => {
                let root = store.root(&room)?;
                let cwd = cwd.as_deref().unwrap_or(&root);
                if !git::contains(cwd, &root) {
                    return Err("Choose the project folder or one of its worktrees.".into());
                }
                let folder = super::mcp::directory_exists(Path::new(cwd))
                    .ok_or("The workspace folder is unavailable.")?;
                let engine = engine.as_deref().unwrap_or("codex");
                if !engines().iter().any(|item| item.id == engine) {
                    return Err("Choose a supported engine.".into());
                }
                let chat = store.create_chat(
                    &room,
                    bounded(&name, 64)?,
                    folder.to_str().ok_or("Invalid workspace folder.")?,
                    engine,
                )?;
                store.save_chat_prefs(
                    &chat,
                    driver::safe_token(model.as_deref()),
                    driver::safe_token(reasoning.as_deref()),
                    preference(sandbox.as_deref(), &["read-only", "workspace-write", "danger-full-access"], "workspace-write"),
                    preference(approval.as_deref(), &["untrusted", "on-failure", "on-request", "never"], "on-request"),
                )?;
                chat
            }
            Action::Snapshot { chat } => chat,
            Action::Send { chat, request, text, attachments } => {
                let task = store.chat_waiting_for_user(&chat)?;
                let text = crate::workspace::attachments::merge(store, &text, &attachments)?;
                self.launch(store, &chat, &canonical_id(&request)?, bounded(&text, 24000)?, task.as_deref())?;
                chat
            }
            Action::Stop { chat } => {
                self.control(&chat, Control::Stop)?;
                chat
            }
            Action::Steer { chat, request, text } => {
                let request = canonical_id(&request)?;
                let text = bounded(&text, 24000)?.to_owned();
                if let Some(sender) = self.sender(&chat)? {
                    sender.send(Control::Steer { request, text }).map_err(|_| "The turn has already ended.".to_owned())?;
                } else {
                    store.enqueue(&chat, &request, &text, "steer")?;
                }
                return store.chat_snapshot(&chat);
            }
            Action::Queue { chat, request, text } => {
                let request = canonical_id(&request)?;
                let text = bounded(&text, 24000)?.to_owned();
                store.enqueue(&chat, &request, &text, "queue")?;
                if let Some(sender) = self.sender(&chat)? {
                    let _ = sender.send(Control::Wake);
                }
                return store.chat_snapshot(&chat);
            }
            Action::CancelQueued { chat, id } => {
                store.cancel_queued(&chat, &id)?;
                return store.chat_snapshot(&chat);
            }
            Action::Approval { chat, token, accept, remember, reason } => {
                let card = store.chat_snapshot(&chat)?["approval"].clone();
                if card["token"].as_str() != Some(&token) || (accept && card["allow"] != true) {
                    return Err("This approval is no longer pending.".into());
                }
                if remember.is_some() && (!accept || card["remember"] != true || !matches!(remember.as_deref(), Some("chat" | "project"))) {
                    return Err("This approval cannot be remembered.".into());
                }
                let reason = reason.map(|reason| reason.chars().take(1000).collect::<String>());
                return self.reply(store, chat, token, accept, json!({"remember":remember,"feedback":reason}));
            }
            Action::AnswerQuestion { chat, token, answers } => return self.reply(store, chat, token, true, json!({"kind":"question","answers":answers})),
            Action::DecidePlan { chat, token, accept, feedback } => return self.reply(store, chat, token, accept, json!({"kind":"plan","feedback":feedback})),
            Action::AnswerElicitation { chat, token, action, content } => return self.reply(store, chat, token, action != "decline", json!({"kind":"elicitation","action":action,"content":content})),
            Action::GrantPermissions { chat, token, permissions, scope } => return self.reply(store, chat, token, true, json!({"kind":"permissions","permissions":permissions,"scope":scope})),
            Action::UpdatePrefs { chat, model, reasoning, sandbox, approval } => {
                let cur = store.chat(&chat)?;
                let m = match model { Some(ref v) => driver::safe_token(Some(v)), None => cur.model.as_deref() }.map(str::to_owned);
                let r = match reasoning { Some(ref v) => driver::safe_token(Some(v)), None => cur.reasoning.as_deref() }.map(str::to_owned);
                let s = preference(sandbox.as_deref(), &["read-only", "workspace-write", "danger-full-access"], &cur.sandbox).to_owned();
                let a = preference(approval.as_deref(), &["untrusted", "on-failure", "on-request", "never"], &cur.approval).to_owned();
                store.save_chat_prefs(&chat, m.as_deref(), r.as_deref(), &s, &a)?;
                chat
            }
        };
        store.chat_snapshot(&chat)
    }

    fn control(&self, chat: &str, control: Control) -> Result<(), String> {
        let sender = self
            .0
            .lock()
            .map_err(|err| err.to_string())?
            .get(chat)
            .map(|job| job.sender.clone())
            .ok_or("The turn has already ended.")?;
        sender
            .send(control)
            .map_err(|_| "The turn has already ended.".into())
    }

    pub(super) fn stop_task(&self, store: &Store, chat: &str, task: &str) -> Result<(), String> {
        let active: bool = store.connect()?.query_row(
            "SELECT EXISTS(SELECT 1 FROM managed_chat c WHERE c.id=?1 AND c.status IN ('running','approval')
            AND ?2=(SELECT key FROM chat_message WHERE chat=c.id AND role='user' ORDER BY seq DESC LIMIT 1))",
            [chat,task], |row| row.get(0),
        ).map_err(super::store::error)?;
        if active { self.control(chat, Control::Stop)?; }
        Ok(())
    }

    pub fn evict(&self, chat: &str) {
        let job = self.0.lock().ok().and_then(|mut jobs| jobs.remove(chat));
        if let Some(job) = job {
            let _ = job.sender.send(Control::Evict);
            hud_platform_win::process_job::terminate(job.pid.load(Ordering::SeqCst));
        }
    }

    fn sender(&self, chat: &str) -> Result<Option<mpsc::Sender<Control>>, String> {
        Ok(self.0.lock().map_err(|err| err.to_string())?.get(chat).map(|job| job.sender.clone()))
    }

    pub(super) fn launch(
        &self,
        store: &Store,
        chat: &str,
        request: &str,
        prompt: &str,
        task: Option<&str>,
    ) -> Result<(), String> {
        let entry = store.chat(chat)?;
        if !git::contains(&entry.cwd, &store.root(&entry.room)?) {
            return Err("The selected worktree is unavailable.".into());
        }
        if !engines().iter().any(|item| item.id == entry.engine) {
            return Err("Choose a supported engine.".into());
        }
        let read_only = task.map(|id| store.task_read_only(id)).transpose()?.unwrap_or(false);
        if read_only && (entry.engine != "codex" || entry.sandbox != "read-only" || entry.approval != "never") {
            return Err("Scheduled work requires a read-only Codex session with no approval escalation.".into());
        }
        let context = if task.is_none() { super::memory::context(store, &entry.room)? } else { String::new() };
        let mut jobs = self.0.lock().map_err(|err| err.to_string())?;
        if jobs.get(chat).is_some_and(|job| resident::needs_token_rebuild(job.token.is_some(), task.filter(|_| !read_only)) || (read_only && job.token.is_some())) {
            if let Some(job) = jobs.remove(chat) {
                drop(jobs);
                let _ = job.sender.send(Control::Evict);
                hud_platform_win::process_job::terminate(job.pid.load(Ordering::SeqCst));
                resident::wait_until(&job.done);
                return self.launch(store, chat, request, prompt, task);
            }
        }
        if let Some(sender) = jobs.get(chat).map(|job| job.sender.clone()) {
            drop(jobs);
            if !store.reserve_chat_prompt(chat, request, prompt, task)? {
                return Ok(());
            }
            if sender
                .send(Control::Turn {
                    request: request.to_owned(),
                    text: prompt.to_owned(),
                    task: task.map(str::to_owned),
                })
                .is_err()
            {
                let _ = store.chat_state(chat, "interrupted", Some("The resident session ended."), None);
                return Err("The resident session ended.".into());
            }
            return Ok(());
        }
        if !store.reserve_chat_prompt(chat, request, prompt, task)? {
            return Ok(());
        }
        let (sender, receiver) = mpsc::channel();
        let token = task.filter(|_| !read_only).map(|_| Uuid::new_v4().to_string());
        let generation = Uuid::new_v4().to_string();
        let pid = Arc::new(AtomicU32::new(0));
        let done = Arc::new(AtomicBool::new(false));
        let thread_done = Arc::clone(&done);
        jobs.insert(chat.to_owned(), Running { sender, token: token.clone(), pid: Arc::clone(&pid), generation: generation.clone(), done });
        drop(jobs);
        let (service, store, chat_id, request, prompt) = (self.clone(), store.clone(), chat.to_owned(), request.to_owned(), prompt.to_owned());
        let prompt = if context.is_empty() { prompt } else { format!("{context}\n{prompt}") };
        let task = task.map(str::to_owned);
        std::thread::spawn(move || {
            let _mark = resident::MarkDone(thread_done);
            resident::serve(store, pid, chat_id.clone(), entry, request, prompt, receiver, token, task);
            if let Ok(mut jobs) = service.0.lock() {
                if jobs.get(&chat_id).is_some_and(|job| job.generation == generation) {
                    jobs.remove(&chat_id);
                }
            }
        });
        Ok(())
    }
}

fn preference<'a>(value: Option<&'a str>, allowed: &[&str], fallback: &'a str) -> &'a str {
    match value.map(str::trim) {
        Some(value) if allowed.contains(&value) => value,
        _ => fallback,
    }
}
