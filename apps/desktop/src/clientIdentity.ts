/** Keep aligned with `crates/hud-core/src/clients/resolve.rs`. */
export function clientId(agent: string, surface?: string | null): string {
  const raw = (surface ?? "").trim().toLowerCase();
  if (agent === "codex" && raw === "desktop") return "codex-desktop";
  if (agent === "codex" && (raw === "ide" || raw === "vscode")) return "codex-ide";
  if (
    agent === "claude_code" &&
    ["desktop", "claude-desktop", "claude-desktop-3p", "local-agent", "cowork"].includes(raw)
  ) {
    return "claude-desktop";
  }
  if (agent === "antigravity" && raw === "ide") return "antigravity-ide";
  if (agent === "antigravity" && (raw === "cli" || raw.startsWith("cli "))) return "antigravity-cli";
  if (agent === "kimi" && raw === "desktop") return "kimi-desktop";
  return agent;
}
