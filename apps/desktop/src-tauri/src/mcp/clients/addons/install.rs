use super::{directory, CLIENTS};
use crate::mcp::journal::write_private_bytes;
use crate::mcp::sender::client_id;
use hud_core::AgentKind;
use hud_platform_win::acl::private_directory;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const MAILBOX: &str = include_str!("script/mailbox.js");

pub fn prepare(data: &Path, client: AgentKind) -> Result<Value, String> {
    if !CLIENTS.contains(&client) { return Err("This client has no delivery add-on.".into()); }
    let home = super::super::user_home().ok_or("Windows user profile was not found.")?;
    private_directory(data.parent().ok_or("Agent HUD data directory is unavailable.")?)?;
    private_directory(data)?;
    private_directory(&data.join("addons"))?;
    let directory = directory(data, client);
    private_directory(&directory)?;
    for folder in ["sessions", "prompts", "starts", "hosts", "calls"] {
        private_directory(&directory.join(folder))?;
    }
    let (file, script) = match client {
        AgentKind::DeepSeek => ("agent-hud.mjs", include_str!("script/deepseek.mjs")),
        AgentKind::Pi => ("agent-hud.ts", include_str!("script/pi.ts")),
        AgentKind::OpenCode => ("agent-hud.js", include_str!("script/opencode.js")),
        _ => unreachable!("supported add-on was checked"),
    };
    let literal = serde_json::to_string(&directory).map_err(|error| error.to_string())?;
    let body = MAILBOX.replace("__AGENT_HUD_CHANNEL__", &literal) + script;
    write_private_bytes(&directory, file, body.as_bytes())?;
    let file = directory.join(file);
    let mut value = json!({"client":client_id(client),"file":file});
    match client {
        AgentKind::DeepSeek => {
            let config = std::env::var_os("DSH_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".dsh"))
                .join("cordis.patch.yml");
            let quoted = serde_json::to_string(&file).map_err(|error| error.to_string())?;
            value["configPath"] = json!(config);
            value["snippet"] = json!(format!("- insert:\n    - id: agent-hud-windows-delivery\n      name: {quoted}\n"));
            value["instruction"] = json!("Append the YAML list entry to cordis.patch.yml, then restart DeepSeek Harness.");
        }
        AgentKind::Pi => {
            let config = std::env::var_os("PI_CODING_AGENT_DIR").map(PathBuf::from)
                .unwrap_or_else(|| home.join(".pi/agent")).join("extensions");
            value["installPath"] = json!(config.join("agent-hud-delivery.ts"));
            value["instruction"] = json!("Copy the prepared file to the extension path and restart Pi.");
        }
        AgentKind::OpenCode => {
            let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"))
                .join("opencode/plugin");
            value["installPath"] = json!(config.join("agent-hud-delivery.js"));
            value["instruction"] = json!("Copy the prepared file to the plugin path and restart OpenCode.");
        }
        _ => unreachable!("supported add-on was checked"),
    }
    Ok(value)
}
