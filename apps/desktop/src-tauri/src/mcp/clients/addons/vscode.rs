use crate::mcp::journal::write_private_bytes;
use hud_platform_win::acl::private_directory;
use serde_json::{json, Value};
use std::path::Path;

const PKG_JSON: &str = include_str!("../../../../../../../extensions/vscode-bridge/package.json");
const EXTENSION_JS: &str = include_str!("../../../../../../../extensions/vscode-bridge/out/extension.js");
const README_MD: &str = include_str!("../../../../../../../extensions/vscode-bridge/README.md");

pub fn install_bridge(data: &Path) -> Result<Value, String> {
    let home = super::super::user_home().ok_or("Windows user profile was not found.")?;
    for client_dir in ["cline", "roo_code", "kilo"] {
        let base = data.join("addons").join(client_dir);
        private_directory(&base)?;
        for sub in ["sessions", "prompts", "starts", "hosts", "calls"] {
            private_directory(&base.join(sub))?;
        }
    }
    let ext_dir = home
        .join(".vscode")
        .join("extensions")
        .join("agent-hud.vscode-bridge-0.1.0");
    std::fs::create_dir_all(ext_dir.join("out")).map_err(|e| format!("Could not create bridge directory: {e}"))?;
    write_private_bytes(&ext_dir, "package.json", PKG_JSON.as_bytes())?;
    write_private_bytes(&ext_dir.join("out"), "extension.js", EXTENSION_JS.as_bytes())?;
    write_private_bytes(&ext_dir, "README.md", README_MD.as_bytes())?;
    Ok(json!({
        "extensionId": "agent-hud.vscode-bridge",
        "extensionDir": ext_dir,
        "instruction": "Reload VS Code (Developer: Reload Window) to activate Agent HUD Bridge.",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_non_empty_bridge_bundle() {
        assert!(PKG_JSON.contains("agentHudBridge.status"));
        assert!(EXTENSION_JS.contains("activate"));
        assert!(README_MD.contains("VS Code Bridge"));
    }
}
