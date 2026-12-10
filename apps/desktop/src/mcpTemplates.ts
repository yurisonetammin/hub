export const MANUAL_MCP_CLIENTS = [
  "codex",
  "claude",
  "claude-desktop",
  "antigravity",
  "cursor",
  "workbuddy",
  "codebuddy",
  "codebuddy-cn",
  "deepseek",
  "trae",
  "trae-cn",
  "zcode",
  "qoder",
  "qoder-cn",
  "qoder-work",
  "kimi",
  "opencode",
  "kilo",
  "mimo-code",
  "teleagent",
  "pi",
  "oh-my-pi",
  "gemini-cli",
  "qwen",
  "copilot",
  "droid",
  "command-code",
  "prime-agent",
  "muse-code",
  "step-code",
  "hermes",
  "openclaw",
  "goose",
  "cline",
  "roo-code",
  "devin",
  "grok-cli",
  "minimax-code",
] as const;

export function formatMcpSnippet(client: string, command: string, baseArgs: string[]): string {
  const args = [...baseArgs, "--client", client];
  if (client === "codex" || client === "grok-cli" || client === "step-code") {
    return `[mcp_servers.agent-hud]\ncommand = ${JSON.stringify(command)}\nargs = ${JSON.stringify(args)}\n`;
  }
  if (client === "hermes") {
    return `mcp_servers:\n  agent-hud:\n    command: ${JSON.stringify(command)}\n    args: ${JSON.stringify(args)}\n`;
  }
  if (client === "goose") {
    return `extensions:\n  agent-hud:\n    enabled: true\n    type: stdio\n    name: agent-hud\n    cmd: ${JSON.stringify(command)}\n    args: ${JSON.stringify(args)}\n    timeout: 300\n`;
  }
  if (client === "opencode" || client === "kilo" || client === "mimo-code" || client === "teleagent") {
    return JSON.stringify({mcp: {"agent-hud": {type: "local", command: [command, ...args], enabled: true}}}, null, 2);
  }
  if (client === "zcode") {
    return JSON.stringify({mcp: {servers: {"agent-hud": {type: "stdio", command, args}}}}, null, 2);
  }
  if (client === "openclaw") {
    return JSON.stringify({mcp: {servers: {"agent-hud": {command, args}}}}, null, 2);
  }
  if (client === "muse-code") {
    return JSON.stringify({schema_version: 1, mcp_servers: {"agent-hud": {command, args}}}, null, 2);
  }
  if (client === "droid" || client === "codebuddy" || client === "codebuddy-cn") {
    return JSON.stringify({mcpServers: {"agent-hud": {type: "stdio", command, args}}}, null, 2);
  }
  if (client === "copilot") {
    return JSON.stringify({mcpServers: {"agent-hud": {type: "local", command, args}}}, null, 2);
  }
  if (client === "trae" || client === "trae-cn") {
    return JSON.stringify({mcpServers: {"agent-hud": {command: `"${command}"`, args}}}, null, 2);
  }
  return JSON.stringify({mcpServers: {"agent-hud": {command, args}}}, null, 2);
}
