use super::{directory, CLIENTS};
use crate::mcp::journal::write_private_bytes;
use crate::mcp::sender::client_id;
use hud_core::AgentKind;
use hud_platform_win::acl::private_directory;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const MAILBOX: &str = include_str!("script/mailbox.js");

pub fn prepare(data: &Path, client: AgentKind) -> Result<Value, String> {
    if !CLIENTS.contains(&client) {
        return Err("This client has no delivery add-on.".into());
    }
    let home = super::super::user_home().ok_or("Windows user profile was not found.")?;
    private_directory(data.parent().ok_or("Agent HUD data directory is unavailable.")?)?;
    private_directory(data)?;
    private_directory(&data.join("addons"))?;
    let directory = directory(data, client);
    private_directory(&directory)?;
    for folder in ["sessions", "prompts", "starts", "hosts", "calls"] {
        private_directory(&directory.join(folder))?;
    }
    let mut value = json!({ "client": client_id(client), "mailboxDir": directory });
    if matches!(client, AgentKind::Cline | AgentKind::RooCode) {
        value["extensionId"] = json!("agent-hud.vscode-bridge");
        value["extensionDir"] = json!(home.join(".vscode").join("extensions").join("agent-hud.vscode-bridge-0.1.0"));
        value["instruction"] = json!("Install and enable the Agent HUD VS Code Bridge extension, then reload VS Code.");
        return Ok(value);
    }
    let (file, script) = match client {
        AgentKind::DeepSeek => ("agent-hud.mjs", include_str!("script/deepseek.mjs")),
        AgentKind::Pi | AgentKind::OhMyPi | AgentKind::StepCode => ("agent-hud.ts", include_str!("script/pi.ts")),
        AgentKind::OpenCode | AgentKind::Kilo | AgentKind::MimoCode => ("agent-hud.js", include_str!("script/opencode.js")),
        _ => unreachable!("supported add-on was checked"),
    };
    let literal = serde_json::to_string(&directory).map_err(|error| error.to_string())?;
    let body = MAILBOX.replace("__AGENT_HUD_CHANNEL__", &literal) + script;
    write_private_bytes(&directory, file, body.as_bytes())?;
    let file = directory.join(file);
    value["file"] = json!(file);
    match client {
        AgentKind::DeepSeek => {
            let config = env_or_home("DSH_HOME", &home, ".dsh").join("cordis.patch.yml");
            let quoted = serde_json::to_string(&file).map_err(|error| error.to_string())?;
            value["configPath"] = json!(config);
            value["snippet"] = json!(format!("- insert:\n    - id: agent-hud-windows-delivery\n      name: {quoted}\n"));
            value["instruction"] = json!("Append the YAML list entry to cordis.patch.yml, then restart DeepSeek Harness.");
        }
        AgentKind::Pi => {
            let config = env_or_home("PI_CODING_AGENT_DIR", &home, ".pi/agent").join("extensions");
            value["installPath"] = json!(config.join("agent-hud-delivery.ts"));
            value["instruction"] = json!("Copy the prepared file to the extension path and restart Pi.");
        }
        AgentKind::OhMyPi => {
            let config = env_or_home("OMP_CODING_AGENT_DIR", &home, ".omp/agent").join("extensions");
            value["installPath"] = json!(config.join("agent-hud-delivery.ts"));
            value["instruction"] = json!("Copy the prepared file to the extensions path and restart Oh My Pi.");
        }
        AgentKind::StepCode => {
            let config = env_or_home("STEPCODE_AGENT_DIR", &home, ".stepcode/agent").join("extensions");
            value["installPath"] = json!(config.join("agent-hud-delivery.ts"));
            value["instruction"] = json!("Copy the prepared file to the extensions path (or run step install / step --extension) and restart Step Code.");
        }
        AgentKind::OpenCode | AgentKind::Kilo | AgentKind::MimoCode => {
            let sub = match client {
                AgentKind::Kilo => "kilo/plugin",
                AgentKind::MimoCode => "mimocode/plugin",
                _ => "opencode/plugin",
            };
            let config = env_or_home("XDG_CONFIG_HOME", &home, ".config").join(sub);
            value["installPath"] = json!(config.join("agent-hud-delivery.js"));
            value["instruction"] = json!(format!("Copy the prepared file to the plugin path and restart {}.", client.label()));
        }
        _ => unreachable!("supported add-on was checked"),
    }
    Ok(value)
}

fn env_or_home(env_key: &str, home: &Path, fallback_rel: &str) -> PathBuf {
    std::env::var_os(env_key)
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| home.join(fallback_rel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepares_family_delivery_addons_and_vscode_mailboxes() {
        let temp = crate::test_support::TempDir::new().unwrap();
        let data = temp.path().join("mcp");

        for (agent, needle) in [
            (AgentKind::OhMyPi, "agent_end"),
            (AgentKind::StepCode, "agent_end"),
            (AgentKind::Kilo, "AgentHUDDelivery"),
            (AgentKind::MimoCode, "AgentHUDDelivery"),
        ] {
            let value = prepare(&data, agent).unwrap();
            let file = PathBuf::from(value["file"].as_str().unwrap());
            assert!(file.is_file(), "{agent:?} file missing");
            let body = std::fs::read_to_string(&file).unwrap();
            assert!(body.contains("get_replies"), "{agent:?} missing get_replies hook");
            assert!(body.contains(needle), "{agent:?} missing {needle}");
        }

        for agent in [AgentKind::Cline, AgentKind::RooCode] {
            let value = prepare(&data, agent).unwrap();
            assert_eq!(value["extensionId"], "agent-hud.vscode-bridge");
            let mailbox_dir = PathBuf::from(value["mailboxDir"].as_str().unwrap());
            assert!(mailbox_dir.join("sessions").is_dir());
            assert!(mailbox_dir.join("prompts").is_dir());
        }
    }
}
