//! Merge the user's Claude MCP servers with the workbench entry.
//! A broken config must not block the managed session.

use serde_json::{json, Value};

pub fn from_disk(cwd: &std::path::Path, injected: Value) -> (Value, Option<String>) {
    let user = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| std::path::PathBuf::from(home).join(".claude.json"))
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    let project = std::fs::read_to_string(cwd.join(".mcp.json")).unwrap_or_default();
    merge(&user, &project, injected)
}

pub fn merge(user_text: &str, project_text: &str, injected: Value) -> (Value, Option<String>) {
    let mut servers = serde_json::Map::new();
    let mut warning = None;
    for (label, text) in [("user", user_text), ("project", project_text)] {
        if text.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(text) {
            Ok(value) => {
                if let Some(map) = value.get("mcpServers").and_then(Value::as_object) {
                    for (name, entry) in map {
                        if name != "agent-hud" {
                            servers.insert(name.clone(), entry.clone());
                        }
                    }
                }
            }
            Err(_) => warning = Some(format!("Ignored the unreadable {label} MCP config and kept Agent HUD only.")),
        }
    }
    if let Some(entry) = injected.get("mcpServers").and_then(|value| value.get("agent-hud")) {
        servers.insert("agent-hud".into(), entry.clone());
    }
    (json!({ "mcpServers": servers }), warning)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_user_servers_and_replaces_agent_hud() {
        let user = r#"{"mcpServers":{"agent-hud":{"command":"old"},"notes":{"command":"notes"}}}"#;
        let project = r#"{"mcpServers":{"lint":{"command":"lint"}}}"#;
        let injected = json!({"mcpServers":{"agent-hud":{"command":"agent-hud","env":{"AGENT_HUD_MANAGED_TOKEN":"secret"}}}});
        let (merged, warning) = merge(user, project, injected);
        assert!(warning.is_none());
        assert_eq!(merged["mcpServers"]["notes"]["command"], "notes");
        assert_eq!(merged["mcpServers"]["lint"]["command"], "lint");
        assert_eq!(merged["mcpServers"]["agent-hud"]["env"]["AGENT_HUD_MANAGED_TOKEN"], "secret");
        let (fallback, warning) = merge("{", "", json!({"mcpServers":{"agent-hud":{"command":"agent-hud"}}}));
        assert!(warning.is_some());
        assert_eq!(fallback["mcpServers"]["agent-hud"]["command"], "agent-hud");
    }
}
