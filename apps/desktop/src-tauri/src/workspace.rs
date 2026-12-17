mod actions;
mod attachments;
mod budget;
mod board;
mod checkpoint;
mod checkpoint_preview;
mod diff;
mod events;
mod files;
mod git;
mod git_ops;
mod git_setup;
mod github;
mod handoff;
mod managed;
mod media;
mod memory;
mod paths;
mod permissions;
mod picker;
mod remote;
mod runtime;
mod skills;
mod store;
mod terminal;
mod timeline;
mod toolset;
mod tools_ext;
mod triggers;
mod workflow;
mod worker;

pub(crate) use actions::Action;
pub(crate) use toolset::is_tool as is_workspace_tool;
pub(crate) use actions::{bounded, canonical_id};

use crate::mcp::{self, CallContext, McpHost, MessageReceipt};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use store::Store;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

const LABEL: &str = "hud-workspace";

#[derive(Clone)]
pub(crate) struct Workspace(Result<Store, String>, managed::Service, Arc<remote::Manager>);

impl Workspace {
    pub fn start(app: &AppHandle, directory: &Path, host: McpHost) -> Self {
        let store = hud_platform_win::acl::private_directory(directory)
            .and_then(|()| Store::initialize(directory.join("workspace.sqlite")));
        let managed = managed::Service::default();
        let handle = runtime::Handle::new();
        if let Ok(store) = &store {
            let _ = store.1.set(Arc::clone(&handle.0));
            let app_bus = app.clone();
            let sync_store = store.clone();
            let app_sync = app.clone();
            handle.0.bus.set_sink(Arc::new(move |event| {
                if let Some(shared) = app_sync.try_state::<crate::AppSharedState>() {
                    budget::mirror(&shared.manager, &sync_store, event);
                }
                let _ = app_bus.emit_to(LABEL, "workspace://event", event);
            }));
            let media_store = store.clone();
            tauri::async_runtime::spawn(async move {
                let mut clock = tokio::time::interval(std::time::Duration::from_secs(5));
                clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    clock.tick().await;
                    let store = media_store.clone();
                    if let Ok(Err(error)) = tauri::async_runtime::spawn_blocking(move || media::step(&store)).await {
                        tracing::warn!(%error, "Workspace media worker did not finish");
                    }
                }
            });
            let notify = Arc::clone(&handle.0.notify);
            let store = store.clone();
            let managed = managed.clone();
            let host = host.clone();
            tauri::async_runtime::spawn(async move {
                let mut clock = tokio::time::interval(std::time::Duration::from_secs(5));
                clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tokio::select! {
                        _ = notify.notified() => {}
                        _ = clock.tick() => {}
                    }
                    let (store, host, managed) = (store.clone(), host.clone(), managed.clone());
                    if let Ok(Err(error)) = tauri::async_runtime::spawn_blocking(move || worker::step(&store, &host, &managed)).await {
                        tracing::warn!(%error, "Workspace dispatch did not finish");
                    }
                }
            });
        }
        let workspace = Self(store, managed, Arc::new(remote::Manager::default()));
        let _ = handle;
        app.manage(workspace.clone());
        workspace
    }

    fn store(&self) -> Result<&Store, String> {
        self.0.as_ref().map_err(Clone::clone)
    }

    pub fn answer_managed(&self, chat: &str, token: &str, accept: bool) -> Result<bool, String> {
        self.1.send_decision(chat.to_owned(), token.to_owned(), accept, serde_json::json!({}))
    }

    pub fn focus_managed(&self, app: &AppHandle, chat: &str) -> Result<(), String> {
        let store = self.store()?;
        let entry = store.chat(chat)?;
        store.select_room(&entry.room)?;
        crate::standalone_windows::focus_workspace_chat(app, chat, &entry.room)
    }

    pub fn annotate_receipts(&self, rows: &mut [Value]) {
        let Ok(tasks) = self.store().and_then(Store::transport_tasks) else { return };
        for row in rows {
            if let Some(task) = row["id"].as_str().and_then(|id| tasks.get(id)) {
                row["workspaceTask"] = serde_json::json!(task);
            }
        }
    }
}

#[tauri::command]
pub(crate) async fn workspace_action(window: WebviewWindow, workspace: State<'_, Workspace>, host: State<'_, McpHost>, shared: State<'_, crate::AppSharedState>, action: Action) -> Result<Value, String> {
    workspace_only(&window)?;
    let (workspace, host, manager) = (workspace.inner().clone(), host.inner().clone(), shared.manager.clone());
    let workspace_for_cost = workspace.clone();
    let manager_for_remote = manager.clone();
    let mut value = tauri::async_runtime::spawn_blocking(move || match action {
        Action::Managed { action } => workspace.1.command(workspace.store()?, action),
        Action::Media { action } => media::command(workspace.store()?, action),
        Action::Remote { action } => remote::command(workspace.store()?, &workspace.1, &workspace.2, Some(&manager_for_remote), action),
        action => actions::execute(workspace.store()?, &host, &workspace.1, action),
    }).await.map_err(|err| err.to_string())??;
    if let Ok(store) = workspace_for_cost.store() {
        budget::annotate(&manager, store, &mut value);
    }
    Ok(value)
}

#[tauri::command]
pub(crate) async fn workspace_pick_folder(window: WebviewWindow) -> Result<Option<PathBuf>, String> {
    workspace_only(&window)?;
    let owner = window.hwnd().ok().map(|handle| handle.0 as usize);
    tauri::async_runtime::spawn_blocking(move || picker::pick(owner)).await.map_err(|err| err.to_string())?
}

#[tauri::command]
pub(crate) async fn open_workspace_window(app: AppHandle, workspace: State<'_, Workspace>, task: Option<String>) -> Result<(), String> {
    if let Some(task) = task {
        let task = canonical_id(&task)?;
        workspace.store()?.select_task(&task)?;
        crate::standalone_windows::show_workspace_task(&app, Some(&task))
    } else {
        crate::standalone_windows::open_workspace(&app)
    }
}

fn workspace_only(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == LABEL { Ok(()) } else { Err("Open the project workbench to use this action.".into()) }
}
