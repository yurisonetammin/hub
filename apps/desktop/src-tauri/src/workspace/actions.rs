//! Workbench commands. New areas hang off their own action enums so the
//! room match does not become a second copy of every feature.

use super::{board, checkpoint, diff, files, git, git_ops, handoff, managed, media, memory, paths, remote, skills, store::Store, terminal, timeline, triggers, workflow, McpHost};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    Managed { action: managed::Action },
    Media { action: media::Action },
    MediaSpecialists { room: String },
    Snapshot { room: Option<String> },
    OpenProject { path: String },
    DeleteProject { project: String },
    SelectRoom { room: String },
    NewRoom { project: String, name: String },
    Candidates { room: String },
    Invite { room: String, session: String, name: String },
    Post { room: String, text: String, bot: Option<String>, request: Option<String>, #[serde(default)] attachments: Vec<String> },
    CloseTask { room: String, task: String },
    OpenSession { room: String, bot: String },
    UpdatePolicy { room: String, commander: Option<String>, paused: bool, parallel: u8 },
    SetBudget { room: String, #[serde(default)] daily: Option<f64>, #[serde(default)] task: Option<f64> },
    RetryOffline { room: String, task: String },
    FocusTask { task: String },
    AcknowledgeFailure { task: String },
    Worktrees { room: String },
    CreateWorktree { room: String },
    Git { action: git_ops::Action },
    Diff { action: diff::Action },
    Checkpoint { action: checkpoint::Command },
    Files { action: files::Action },
    Terminal { action: terminal::Action },
    Memory { action: memory::Command },
    Skills { action: skills::Command },
    Trigger { action: triggers::Command },
    Remote { action: remote::Action },
    Workflow { action: workflow::Command },
    Board { action: board::Action },
    Handoff { room: String, chat: String, target_engine: String, #[serde(default)] target_model: Option<String> },
    #[serde(rename = "github")]
    GitHub { action: super::github::Action },
    Engines,
    Timeline { room: Option<String>, chat: Option<String> },
}

pub(super) fn execute(store: &Store, host: &McpHost, managed_service: &managed::Service, action: Action) -> Result<Value, String> {
    let room = match action {
        Action::Managed { .. } | Action::Media { .. } => return Err("The workbench action was unavailable.".into()),
        Action::MediaSpecialists { room } => {
            store.media_specialists(&room, &hud_l10n::tr("workspace.media_image_bot"), &hud_l10n::tr("workspace.media_video_bot"))?;
            room
        }
        Action::Snapshot { room } => return snapshot(store, host, room.as_deref()),
        Action::OpenProject { path } => {
            let root = super::mcp::directory_exists(Path::new(path.trim())).ok_or("Choose an existing project folder.")?;
            store.open_project(&root, &hud_l10n::tr("workspace.general"))?
        }
        Action::DeleteProject { project } => {
            store.delete_project(&canonical_id(&project)?)?;
            return snapshot(store, host, None);
        }
        Action::SelectRoom { room } => { store.select_room(&room)?; room }
        Action::NewRoom { project, name } => store.create_room(&project, bounded(&name, 80)?)?,
        Action::Candidates { room } => return candidates(store, host, &room),
        Action::Invite { room, session, name } => {
            let cwd = host.workspace_cwd(&session)?;
            if !git::contains(&cwd, &store.root(&room)?) { return Err("The session belongs to a different project folder.".into()); }
            store.invite(&room, &session, bounded(&name, 64)?)?;
            room
        }
        Action::Post { room, text, bot, request, attachments } => {
            let merged = super::attachments::merge(store, &text, &attachments)?;
            let text = bounded(&merged, 24000)?;
            match bot {
                Some(bot) => {
                    if !host.preferences().enabled { return Err("Enable Agent messaging in Harness settings before assigning work.".into()); }
                    let request = canonical_id(request.as_deref().ok_or("A task requires a request id.")?)?;
                    store.assign(&room, &bot, text, &request)?;
                    store.poke();
                }
                None => { store.post(&room, text)?; store.poke(); }
            }
            room
        }
        Action::CloseTask { room, task } => { store.close_task(&room, &task)?; room }
        Action::UpdatePolicy { room, commander, paused, parallel } => {
            store.update_policy(&room, commander.as_deref(), paused, parallel)?;
            store.poke();
            room
        }
        Action::SetBudget { room, daily, task } => {
            if daily.is_some_and(|value| !value.is_finite() || value < 0.0) || task.is_some_and(|value| !value.is_finite() || value < 0.0) {
                return Err("Enter a budget of zero or more.".into());
            }
            store.set_budgets(&room, daily, task)?;
            room
        }
        Action::RetryOffline { room, task } => { store.retry_offline(&room, &task)?; store.poke(); room }
        Action::FocusTask { task } => {
            let task = canonical_id(&task)?;
            store.select_task(&task)?;
            let mut value = snapshot(store, host, None)?;
            store.pin_task(&mut value, &task)?;
            return Ok(value);
        }
        Action::AcknowledgeFailure { task } => { store.acknowledge_failure(&canonical_id(&task)?)?; return snapshot(store, host, None); }
        Action::Worktrees { room } => return Ok(json!(git::list(Path::new(&store.root(&room)?))?)),
        Action::CreateWorktree { room } => return Ok(json!(git::create(Path::new(&store.root(&room)?), &store.0)?)),
        Action::OpenSession { room, bot } => {
            let session = store.member_session(&room, &bot)?;
            if session.starts_with("managed:") || session.starts_with("media:") { return Ok(json!({ "session": session })); }
            host.focus_workspace_session(&session)?;
            return Ok(Value::Null);
        }
        Action::Git { action } => return git_ops::command(store, managed_service, action),
        Action::Diff { action } => return diff::command(store, managed_service, action),
        Action::Checkpoint { action } => return checkpoint::command(store, action),
        Action::Files { action } => return files::command(store, action),
        Action::Terminal { action } => return terminal::command(store, action),
        Action::Memory { action } => return memory::command(store, action),
        Action::Skills { action } => return skills::command(store, action),
        Action::Trigger { action } => return triggers::command(store, action),
        Action::Remote { .. } => return Err("Remote settings are only available in the desktop workbench.".into()),
        Action::Workflow { action } => return workflow::command(store, managed_service, action),
        Action::Board { action } => return board::command(store, managed_service, action),
        Action::Handoff { room, chat, target_engine, target_model } => return handoff_room(store, managed_service, &room, &chat, &target_engine, target_model.as_deref()),
        Action::GitHub { action } => return super::github::command(store, action),
        Action::Engines => return Ok(json!({ "engines": engine_rows(), "fallback": managed::fallback_prompt("pi", "summary").is_some() })),
        Action::Timeline { room, chat } => return timeline::build(store, room.as_deref(), chat.as_deref()),
    };
    let _ = canonical_room(&room);
    snapshot(store, host, Some(&room))
}

fn candidates(store: &Store, host: &McpHost, room: &str) -> Result<Value, String> {
    let root = store.root(room)?;
    let folders = git::checkout_paths(Path::new(&root));
    let root_path = Path::new(&root).to_path_buf();
    let listed = host.user_sessions();
    let rows = listed["sessions"].as_array().into_iter().flatten().filter(|row| {
        !row["id"].as_str().unwrap_or("").starts_with("workspace-managed:")
            && row["cwd"].as_str().is_some_and(|cwd| paths::admits(cwd, &root_path, &folders))
    }).cloned().collect::<Vec<_>>();
    Ok(json!(rows))
}

fn handoff_room(store: &Store, service: &managed::Service, room: &str, chat: &str, engine: &str, model: Option<&str>) -> Result<Value, String> {
    let entry = store.chat(chat)?;
    if entry.room != room { return Err("That conversation is in another room.".into()); }
    let mut messages = store.transcript(chat).unwrap_or_default();
    let notes = store.notes(room)?.into_iter().filter_map(|note| note["content"].as_str().map(|text| format!("note: {text}"))).collect::<Vec<_>>();
    messages.extend(notes);
    let text = format!("{}\nModel: {}", handoff::prompt_from(&messages, Path::new(&entry.cwd)), model.unwrap_or("default"));
    let created = store.create_chat(room, &format!("handoff-{engine}"), &entry.cwd, engine)?;
    store.save_chat_prefs(&created, model, entry.reasoning.as_deref(), &entry.sandbox, &entry.approval)?;
    store.set_handoff_from(&created, chat)?;
    let request = Uuid::new_v4().to_string();
    if installed(engine) {
        service.launch(store, &created, &request, &text, None)?;
    } else {
        store.enqueue(&created, &request, &text, "handoff")?;
    }
    Ok(json!({ "chat": created, "engine": engine }))
}

fn engine_rows() -> Vec<Value> {
    managed::engines().iter().map(|engine| {
        let mut row = serde_json::to_value(engine).unwrap_or_else(|_| json!({ "id": engine.id, "label": engine.label }));
        row["installed"] = json!(installed(engine.id));
        row
    }).collect()
}

fn installed(id: &str) -> bool {
    match id {
        "codex" => hud_core::clients::run_program("codex", hud_core::clients::saved_program_path("codex").as_deref()).is_some(),
        "claude-code" => hud_core::clients::run_program("claude-code", hud_core::clients::saved_program_path("claude-code").as_deref()).is_some()
            || crate::mcp::claude_executable().is_some(),
        other => managed::installed(other),
    }
}

pub(super) fn snapshot(store: &Store, host: &McpHost, room: Option<&str>) -> Result<Value, String> {
    let mut result = store.snapshot(room)?;
    let mut attention = store.attention(&host.workspace_attention())?;
    for row in &mut attention {
        if row.get("kind").is_none() { row["kind"] = json!("task_attention"); }
    }
    if let Ok(extra) = store.inbox_extra() { attention.extend(extra); }
    result["attention"] = json!(attention);
    result["eventSeq"] = json!(store.event_seq());
    result["sidebar"] = store.sidebar_projects()?;
    store.tag_quota(&mut result);
    Ok(result)
}

pub(crate) fn bounded(value: &str, limit: usize) -> Result<&str, String> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > limit {
        return Err(format!("Enter between 1 and {limit} characters."));
    }
    Ok(value)
}

pub(crate) fn canonical_id(value: &str) -> Result<String, String> {
    Uuid::parse_str(value).map(|id| id.to_string()).map_err(|_| "Invalid task id.".into())
}

pub(super) fn canonical_room(room: &str) -> &str { room }
