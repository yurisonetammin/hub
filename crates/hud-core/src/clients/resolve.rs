use crate::protocol::AgentKind;

/// The settings client that owns a session. Unknown surfaces stay on the
/// agent's own id so old ledger rows remain visible there.
pub fn client_id(agent: AgentKind, surface: Option<&str>) -> &'static str {
    let raw = surface.unwrap_or("").trim().to_ascii_lowercase();
    match agent {
        AgentKind::Codex if raw == "desktop" => "codex-desktop",
        AgentKind::Codex if raw == "ide" || raw == "vscode" => "codex-ide",
        AgentKind::ClaudeCode
            if matches!(
                raw.as_str(),
                "desktop" | "claude-desktop" | "claude-desktop-3p" | "local-agent" | "cowork"
            ) =>
        {
            "claude-desktop"
        }
        AgentKind::Antigravity if raw == "ide" => "antigravity-ide",
        AgentKind::Antigravity if raw == "cli" || raw.starts_with("cli ") => "antigravity-cli",
        AgentKind::Kimi if raw == "desktop" => "kimi-desktop",
        _ => crate::agents::registry::descriptor(agent).id,
    }
}
