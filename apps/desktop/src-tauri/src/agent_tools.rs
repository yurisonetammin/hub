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
    let flights = app.clone();
    let host = McpHost::new(manager, directory.clone(), move |receipt| {
        let _ = flights.emit("hud://flight", receipt);
    });
    app.manage(HudDesign::load(&directory));
    let design_app = app.clone();
    host.register_extra(HudDesign::tools(), move |name, args, _| {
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
pub fn agent_tool_messages(
    window: WebviewWindow,
    host: State<'_, McpHost>,
) -> Result<Vec<MessageReceipt>, String> {
    drawer_only(&window)?;
    Ok(host.user_messages())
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
    match action.as_str() {
        "status" => Ok(client_setup::status(&places)),
        "install" => client_setup::apply(&places, client.as_deref().unwrap_or(""), true),
        "remove" => client_setup::apply(&places, client.as_deref().unwrap_or(""), false),
        _ => Err("Unknown MCP setup action.".into()),
    }
}
