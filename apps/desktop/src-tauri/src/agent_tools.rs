use crate::{
    hud_design::HudDesign,
    inspector::Inspector,
    mcp::{self, client_setup, McpHost, MessageReceipt, Preferences},
};
use hud_core::HudStateManager;
use serde_json::Value;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

pub fn start(app: &AppHandle, manager: HudStateManager, directory: PathBuf) {
    hud_core::clients::publish_program_paths_from_config(&manager.config());
    let flights = app.clone();
    let host = McpHost::new(manager, directory.clone(), move |receipt| {
        let _ = flights.emit("hud://flight", receipt);
    });
    app.manage(HudDesign::load(&directory));
    let design_app = app.clone();
    let workspace = crate::workspace::Workspace::start(app, &directory, host.clone());
    let mut tools = HudDesign::tools();
    tools.extend(workspace.tools());
    host.register_extra(tools, move |name, args, context| {
        if crate::workspace::is_workspace_tool(name) {
            return workspace.call(&design_app.state::<McpHost>(), name, args, context);
        }
        design_app
            .state::<HudDesign>()
            .call(&design_app, name, args)
    });
    let inspector = Inspector::new(&directory);
    app.manage(inspector.clone());
    app.manage(host.clone());
    mcp::start(host);
    inspector.start(app.clone());
    tauri::async_runtime::spawn_blocking(|| {
        if let Some(places) = client_setup::Places::current() {
            client_setup::repair(&places);
        }
    });
}

fn drawer_only(window: &WebviewWindow) -> Result<(), String> {
    surface_allowed(window, false)
}

fn settings_allowed(window: &WebviewWindow) -> Result<(), String> {
    surface_allowed(window, true)
}

fn surface_allowed(window: &WebviewWindow, settings: bool) -> Result<(), String> {
    let label = window.label();
    if label.starts_with("hud-rail") || (settings && label == "hud-settings") {
        Ok(())
    } else {
        Err("Open the Agent HUD drawer to manage Agent Tools.".into())
    }
}

#[tauri::command]
pub fn agent_tools_status(
    window: WebviewWindow,
    host: State<'_, McpHost>,
) -> Result<Value, String> {
    settings_allowed(&window)?;
    Ok(host.status())
}

#[tauri::command]
pub fn set_agent_messaging(
    window: WebviewWindow,
    host: State<'_, McpHost>,
    enabled: bool,
) -> Result<Value, String> {
    drawer_only(&window)?;
    host.set_enabled(enabled)
}

#[tauri::command]
pub fn prepare_claude_messaging(
    window: WebviewWindow,
    host: State<'_, McpHost>,
) -> Result<Value, String> {
    settings_allowed(&window)?;
    host.prepare_claude_plugin()
}

#[tauri::command]
pub fn prepare_delivery_addon(
    window: WebviewWindow,
    host: State<'_, McpHost>,
    client: String,
) -> Result<Value, String> {
    settings_allowed(&window)?;
    host.prepare_delivery_addon(&client)
}

#[tauri::command]
pub async fn agent_tool_sessions(
    window: WebviewWindow,
    host: State<'_, McpHost>,
) -> Result<Value, String> {
    drawer_only(&window)?;
    let host = host.inner().clone();
    tauri::async_runtime::spawn_blocking(move || host.user_sessions())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_agent_turn(
    window: WebviewWindow,
    host: State<'_, McpHost>,
    session: String,
    turn: String,
    request_id: String,
) -> Result<MessageReceipt, String> {
    drawer_only(&window)?;
    let host = host.inner().clone();
    tauri::async_runtime::spawn_blocking(move || host.hud_stop(&session, Some(&turn), &request_id))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
pub fn agent_tool_messages(
    window: WebviewWindow,
    host: State<'_, McpHost>,
    workspace: State<'_, crate::workspace::Workspace>,
) -> Result<Vec<serde_json::Value>, String> {
    drawer_only(&window)?;
    let mut rows = host.user_messages();
    workspace.annotate_receipts(&mut rows);
    Ok(rows)
}

#[tauri::command]
pub fn withdraw_agent_message(window: WebviewWindow, host: State<'_, McpHost>, id: String) -> Result<MessageReceipt, String> {
    drawer_only(&window)?;
    host.user_withdraw(&id)
}

#[tauri::command]
pub fn get_messaging_preferences(
    window: WebviewWindow,
    host: State<'_, McpHost>,
) -> Result<Preferences, String> {
    settings_allowed(&window)?;
    Ok(host.preferences())
}

#[tauri::command]
pub fn update_messaging_preferences(
    window: WebviewWindow,
    host: State<'_, McpHost>,
    preferences: Preferences,
) -> Result<Preferences, String> {
    settings_allowed(&window)?;
    host.update_preferences(preferences)
}

#[tauri::command]
pub fn mcp_client_setup(
    window: WebviewWindow,
    action: String,
    client: Option<String>,
) -> Result<serde_json::Value, String> {
    settings_allowed(&window)?;
    let places = client_setup::Places::current().ok_or("Agent HUD could not find this user profile.")?;
    let client = client.as_deref().unwrap_or("");
    match action.as_str() {
        "status" => Ok(client_setup::status(&places)),
        "install" => client_setup::apply(&places, client, true).map(|()| client_setup::status(&places)),
        "remove" => client_setup::apply(&places, client, false).map(|()| client_setup::status(&places)),
        // Turns a server the person turned off back on, as they asked.
        "turn_on" => client_setup::turn_on(&places, client).map(|()| client_setup::status(&places)),
        // Points an installed entry at this executable, keeping the person's fields.
        "update" => client_setup::update(&places, client).map(|()| client_setup::status(&places)),
        _ => Err("Unknown MCP setup action.".into()),
    }
}
