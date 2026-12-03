mod chain;
pub(crate) mod client_setup;
mod clients;
mod commit;
mod flights;
mod follow_up;
mod journal;
mod listing;
mod messages;
mod preferences;
mod prompt;
mod relay;
mod sender;
mod stop_mailbox;
mod tools;
mod transcript;

pub use flights::Flight;
pub use journal::MessageReceipt;
pub use preferences::Preferences;
pub use relay::run_relay;
pub use sender::CallContext;
pub use tools::tool;

use hud_core::{AgentKind, HudStateManager};
use hud_platform_win::ipc::{start_json_pipe_server, PipeServerHandle};
use hud_platform_win::stop_delivery::{mcp_pipe_name, StopEvent};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

const REQUEST_LIMIT: usize = 2 * 1024 * 1024;
const RESPONSE_LIMIT: usize = 8 * 1024 * 1024;

type ExtraHandler = dyn Fn(&str, Value, &CallContext) -> Result<Value, String> + Send + Sync;

struct ExtraTools {
    tools: Vec<Value>,
    handler: Arc<ExtraHandler>,
}

struct Inner {
    manager: HudStateManager,
    directory: PathBuf,
    preferences: Mutex<preferences::Preferences>,
    extra: Mutex<Option<ExtraTools>>,
    journal: Mutex<journal::Journal>,
    gates: Mutex<HashMap<String, Weak<Mutex<()>>>>,
    emit: Box<dyn Fn(flights::Flight) + Send + Sync>,
    server: Mutex<Option<PipeServerHandle>>,
}

#[derive(Clone)]
pub struct McpHost(Arc<Inner>);

impl McpHost {
    pub fn new(
        manager: HudStateManager,
        data_dir: PathBuf,
        emit: impl Fn(flights::Flight) + Send + Sync + 'static,
    ) -> Self {
        let directory = data_dir.join("mcp");
        let preferences = preferences::Preferences::load(&directory);
        let journal = journal::Journal::load(directory.clone());
        Self(Arc::new(Inner {
            manager,
            directory,
            preferences: Mutex::new(preferences),
            extra: Mutex::new(None),
            journal: Mutex::new(journal),
            gates: Mutex::new(HashMap::new()),
            emit: Box::new(emit),
            server: Mutex::new(None),
        }))
    }

    pub fn register_extra(
        &self,
        tools: Vec<Value>,
        handler: impl Fn(&str, Value, &CallContext) -> Result<Value, String> + Send + Sync + 'static,
    ) {
        *self.0.extra.lock().unwrap() = Some(ExtraTools { tools, handler: Arc::new(handler) });
    }

    pub fn preferences(&self) -> preferences::Preferences {
        self.0.preferences.lock().unwrap().clone()
    }

    pub fn update_preferences(&self, next: preferences::Preferences) -> Result<preferences::Preferences, String> {
        let mut next = next;
        if next.limit == Some(0) { next.limit = Some(preferences::DEFAULT_LIMIT); }
        next.save(&self.0.directory)?;
        *self.0.preferences.lock().unwrap() = next.clone();
        Ok(next)
    }

    pub fn status(&self) -> Value {
        let preferences = self.preferences();
        json!({
            "enabled": preferences.enabled,
            "running": self.0.server.lock().unwrap().as_ref().is_some_and(PipeServerHandle::is_listening),
            "command": std::env::current_exe().ok(),
            "args": ["--mcp"],
            "claudePluginDir": self.0.directory.join("claude-plugin"),
            "passLimit": preferences.limit,
            "preferences": preferences,
        })
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<Value, String> {
        let mut preferences = self.preferences();
        preferences.enabled = enabled;
        self.update_preferences(preferences)?;
        Ok(self.status())
    }

    pub(crate) fn client_message_state(
        &self,
        client: &hud_core::clients::ClientDef,
    ) -> (&'static str, bool) {
        let at_stop = hud_platform_win::stop_delivery::stop_limit(client.agent).is_some();
        let direct = matches!(client.agent, AgentKind::Codex | AgentKind::ClaudeCode)
            || clients::addons::CLIENTS.contains(&client.agent);
        if !direct && !at_stop {
            return ("unsupported", false);
        }
        let snapshot = self.0.manager.snapshot();
        let prefs = self.preferences();
        if !prefs.enabled || !prefs.allows(sender::client_id(client.agent))
            || !hud_core::clients::client_enabled(&snapshot.config, client.id)
        {
            return ("off", at_stop);
        }
        let reachable = snapshot.sessions.iter().any(|session| {
            hud_core::clients::client_id(session.agent, session.client_surface.as_deref()) == client.id
                && clients::reachability(&self.0.directory, session, true).0 != Some(false)
        });
        (if reachable { "ready" } else { "needs_config" }, at_stop)
    }

    pub fn prepare_claude_plugin(&self) -> Result<Value, String> {
        clients::claude::prepare_plugin(&self.0.directory)
    }

    pub fn prepare_delivery_addon(&self, client: &str) -> Result<Value, String> {
        let client = sender::parse_client(client).ok_or("Unknown delivery client.")?;
        clients::addons::prepare(&self.0.directory, client)
    }

    fn enabled(&self) -> bool {
        self.preferences().enabled
    }

    fn language(&self) -> prompt::Language {
        prompt::Language::from_pref(&self.0.manager.snapshot().config.language)
    }

    pub(super) fn emit_flight(&self, flight: flights::Flight) {
        (self.0.emit)(flight);
    }

    fn execute(&self, command: HostRequest) -> Result<Value, String> {
        match command {
            HostRequest::ListTools => {
                let preferences = self.preferences();
                let mut listed = if preferences.enabled { tools::messaging_tools(&preferences) } else { Vec::new() };
                if let Some(extra) = self.0.extra.lock().unwrap().as_ref() {
                    listed.extend_from_slice(&extra.tools);
                }
                Ok(json!({ "tools": listed }))
            }
            HostRequest::Call { name, arguments, context, request_id, call } => {
                if tools::is_messaging_tool(&name) {
                    if !self.enabled() {
                        return Err("Agent messaging is disabled in Agent HUD settings.".into());
                    }
                    return self.call_messaging(&name, arguments, &context, &request_id, call.as_deref());
                }
                let handler = self.0.extra.lock().unwrap().as_ref().and_then(|extra| {
                    extra.tools.iter().any(|tool| tool["name"] == name).then(|| extra.handler.clone())
                });
                handler.ok_or_else(|| "Unknown MCP tool.".to_owned())?(&name, arguments, &context)
            }
            HostRequest::ClaimStop { event } => Ok(self.claim_stop(event)),
            HostRequest::AcknowledgeStop { event, id } => Ok(self.acknowledge_stop(event, &id)),
            HostRequest::CallResult { call } => {
                let journal = self.0.journal.lock().unwrap();
                Ok(match journal.by_call(&call) {
                    Some(row) => json!({"found": true, "result": row.receipt.result()}),
                    None => json!({"found": false}),
                })
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum HostRequest {
    ListTools,
    Call {
        name: String,
        arguments: Value,
        context: CallContext,
        request_id: String,
        #[serde(default)]
        call: Option<String>,
    },
    CallResult { call: String },
    ClaimStop { event: StopEvent },
    AcknowledgeStop { event: StopEvent, id: String },
}

type HostResponse = Result<Value, String>;

pub fn start(host: McpHost) {
    tauri::async_runtime::spawn(async move {
        let subscriber = Arc::downgrade(&host.0);
        let setup = mcp_pipe_name().and_then(|name| {
            start_json_pipe_server(name, REQUEST_LIMIT, RESPONSE_LIMIT, move |req| {
                let subscriber = subscriber.clone();
                async move {
                    let inner = subscriber.upgrade().ok_or("Agent HUD is shutting down.")?;
                    tokio::task::spawn_blocking(move || McpHost(inner).execute(req))
                        .await
                        .map_err(|_| "Agent HUD could not finish the tool call.")?
                }
            })
        });
        match setup {
            Ok(server) => {
                *host.0.server.lock().unwrap() = Some(server);
                let subscriber = Arc::downgrade(&host.0);
                tauri::async_runtime::spawn(async move {
                    let mut timer = tokio::time::interval(std::time::Duration::from_secs(5));
                    loop {
                        timer.tick().await;
                        let Some(inner) = subscriber.upgrade() else { break; };
                        let _ = tokio::task::spawn_blocking(move || McpHost(inner).reconcile_queues()).await;
                    }
                });
            }
            Err(error) => tracing::warn!("Could not start Agent HUD's MCP endpoint: {error}"),
        }
    });
}

fn directory_exists(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok().filter(|path| path.is_dir())
}
