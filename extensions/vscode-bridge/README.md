# Agent HUD VS Code Bridge

Bridges VS Code agent extensions (**Cline**, **Roo Code**, **Kilo Code**) running inside VS Code's Extension Host to Agent HUD's local messaging mailbox (`%APPDATA%\AgentHUD\mcp\addons\`).

## Build

```powershell
apps\desktop\node_modules\.bin\tsc.cmd -p extensions\vscode-bridge\tsconfig.json
```

## Install

Run:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\install-vscode-bridge.ps1
```

Or click **Install VS Code Bridge** inside Agent HUD (`Agent Tools -> MCP` when Cline, Roo Code, or Kilo is selected), then run **Developer: Reload Window** in VS Code.

## Commands

- `Agent HUD Bridge: Show Status` (`agentHudBridge.status`)
- `Agent HUD Bridge: Check In Now` (`agentHudBridge.checkInNow`)
