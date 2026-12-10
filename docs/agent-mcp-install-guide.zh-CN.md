# Agent HUD MCP 接入与智能体自安装说明书（Windows）

本文档用于两件事：
1. **给用户**：说明如何把别的智能体接入 Agent HUD（既可在 HUD 界面一键安装，也可把本说明书发给目标智能体让它自己完成安装与自检）。
2. **给正在执行安装的智能体**：提供在 Windows 上将 `agent-hud` MCP Server 安全、无损地写入自身配置并完成验证的标准操作流程（SOP）。

---

## 第一部分：给用户——如何让别的智能体安装

### 方式 A：在 Agent HUD 界面一键安装（推荐，最快）
重新构建并运行新版 Agent HUD 后，以下 38 个客户端入口（覆盖全部 42 个本地 stdio MCP 智能体卡片）都可以直接在界面一键写入，无需手动编辑配置：
- **全局 MCP 列表**：打开 Agent HUD 抽屉 → 顶部 **Agent 工具** 图标 → **MCP** 选项卡 → 找到对应客户端点击 **安装**（已安装与本机检测到的客户端会排在最前）。
- **单客户端设置页**：打开设置 → **智能体** → 点进任意支持的客户端详情页 → **Agent 工具** 区域点击 **安装** / **更新** / **启用**。
- 安装后**重启或新开一个目标智能体会话**即可加载 `agent-hud` 工具；如果需要调用 HUD 布局预览或 Agent 互发消息，请先在 **Agent 工具 → 偏好设置** 中打开对应开关。

### 方式 B：让目标智能体自己阅读本说明书并安装
**可以，而且很适合尚未重启、或者使用了自定义配置路径/多编辑器环境的智能体。** 你只需要把下面这段提示词复制发给目标智能体（在对应的 IDE / CLI / 扩展对话中发送）即可：

```text
请先读取 `E:\agentgongztai\Agent HUD\docs\agent-mcp-install-guide.zh-CN.md`，按照其中的 SOP 把 Agent HUD 的本地 MCP Server（`agent-hud`）安装到你当前运行的客户端配置中：
1. 只合并 `agent-hud` 这一项，保留我原有的其他 MCP 服务器、环境变量、注释和自定义字段，修改前先做 `.bak` 备份；
2. 如果你本身支持官方 `mcp add` 命令，优先使用官方命令，否则按文档中对应客户端的路径和格式（JSON / TOML / YAML）写入；
3. 若提示需要重启/重开会话，请明确告诉我；在我重开新会话后，按文档第四节验证 `get_hud` 或 `list_sessions` 是否可用。
```

> 提示：如果 Agent HUD 不在默认路径 `E:\agentgongztai\Agent HUD\bin\agent-hud.exe`，把实际路径一并告诉它，或让它从正在运行的 `agent-hud.exe` 进程路径自动定位。

---

## 第二部分：给智能体——自安装标准操作流程（SOP）

当你收到用户指令“安装 Agent HUD MCP”时，按以下 4 步执行。

### 第 1 步：确认 `agent-hud.exe` 路径并检查主程序是否运行

1. 默认可执行文件路径优先按以下顺序查找（Windows）：
   - 用户明确提供的路径；
   - 仓库打包输出路径：`E:\agentgongztai\Agent HUD\bin\agent-hud.exe`；
   - 当前正在运行的 Agent HUD 进程路径（PowerShell）：
     ```powershell
     Get-Process agent-hud -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Path
     ```
2. 确认文件存在（`Test-Path <exe>`）。**注意**：MCP 客户端只是通过 stdio 拉起 `agent-hud.exe --mcp --client <id>` 作为中继，真正提供服务的是**正在运行的 Agent HUD 桌面主进程**。若 `Get-Process agent-hud` 为空，请提醒用户先启动 Agent HUD。

### 第 2 步：安全合并原则（必须遵守）

1. **禁止整文件覆盖**：读写任何已有配置文件前，先保存 `<原路径>.bak` 备份。
2. **只增改 `agent-hud` 项**：保留文件内其他 MCP Server、全局配置、环境变量、超时设置；对 JSONC/TOML/YAML 尽量保留原有结构与注释；若用户先前手动关闭了 `agent-hud`（如 `disabled: true` / `enabled: false`），先向用户确认再启用。
3. **优先使用客户端自带 CLI（如适用）**：
   - **Codex**：先用 `codex mcp get agent-hud` 检查；未接入时运行：
     ```powershell
     codex mcp add agent-hud -- 'E:\agentgongztai\Agent HUD\bin\agent-hud.exe' --mcp --client codex
     ```
   - **Claude Code**：支持 `claude mcp add --scope user agent-hud -- 'E:\agentgongztai\Agent HUD\bin\agent-hud.exe' --mcp --client claude`，或直接合并 `~/.claude.json`。
   - **Gemini CLI / Qwen Code / Factory Droid / Command Code / CodeBuddy**：均可使用各自官方 `mcp add` 命令或直接按第 3 步表中的路径合并 JSON。
4. **Windows 路径转义**：
   - JSON 字符串内反斜杠必须双写，例如 `"E:\\agentgongztai\\Agent HUD\\bin\\agent-hud.exe"`；
   - TOML 双引号字符串同理（`"E:\\agentgongztai\\..."`）；
   - **TRAE / TRAE CN 特例**：`command` 字段需带外层双引号，即 JSON 值为 `"\"E:\\agentgongztai\\Agent HUD\\bin\\agent-hud.exe\""`。

### 第 3 步：全量 38 个客户端配置路径与格式速查表

> 下表所有客户端的通用参数为 `["--mcp", "--client", "<client-id>"]`。若下文某格式标注了特殊字段（如 `type`、`command` 为数组、`schema_version` 等），请严格按该格式写入。

#### A. JSON（标准 `mcpServers` 根键）

根结构模板（未注明特殊变体时使用此模板）：
```json
{
  "mcpServers": {
    "agent-hud": {
      "command": "E:\\agentgongztai\\Agent HUD\\bin\\agent-hud.exe",
      "args": ["--mcp", "--client", "<client-id>"]
    }
  }
}
```

| Client ID | 对应客户端 | Windows 配置文件路径（优先顺序） | 特殊字段 / 注意事项 |
| --- | --- | --- | --- |
| `claude` | Claude Code CLI | `%USERPROFILE%\.claude.json` | 无；技能目录 `~/.claude/skills/agent-hud-messaging` |
| `claude-desktop` | Claude Desktop | 1. `%APPDATA%\Claude\claude_desktop_config.json`<br>2. MSIX/Store 版：`%LOCALAPPDATA%\Packages\Claude_*\LocalCache\Roaming\Claude\claude_desktop_config.json` | 若是微软商店 MSIX 安装，改标准路径会被忽略，必须写进 `Packages\Claude_*` 下的路径 |
| `antigravity` | Antigravity（Desktop / IDE / CLI） | `%USERPROFILE%\.gemini\config\mcp_config.json` | 三端共用此全局 MCP 配置 |
| `cursor` | Cursor | `%USERPROFILE%\.cursor\mcp.json` | 技能目录 `~/.cursor/skills/agent-hud-messaging` |
| `trae` | TRAE | `%APPDATA%\Trae\User\mcp.json` | `command` 值需外包双引号：`'"E:\\...\\agent-hud.exe"'` |
| `trae-cn` | TRAE CN | `%APPDATA%\Trae CN\User\mcp.json` | `command` 值需外包双引号：`'"E:\\...\\agent-hud.exe"'` |
| `workbuddy` | WorkBuddy | `%USERPROFILE%\.workbuddy\mcp.json` | 无 |
| `codebuddy` | CodeBuddy | `$env:CODEBUDDY_CONFIG_DIR`（不含 `.workbuddy`）或 `%USERPROFILE%\.codebuddy` 下的 `.mcp.json`（若已存在 `mcp.json` 则优先写入 `mcp.json`） | 需带 `"type": "stdio"` |
| `codebuddy-cn` | CodeBuddy CN | `%USERPROFILE%\.codebuddy-cn\.mcp.json`（若已存在 `mcp.json` 则优先写入 `mcp.json`） | 需带 `"type": "stdio"` |
| `qoder` | Qoder | `$env:QODER_CONFIG_DIR\settings.json` 或 `%USERPROFILE%\.qoder\settings.json` | 与 Qoder 其他设置共存 |
| `qoder-cn` | Qoder CN | `$env:QODERCN_CONFIG_DIR\settings.json` 或 `%USERPROFILE%\.qoder-cn\settings.json` | 与其他设置共存 |
| `qoder-work` | QoderWork（旧记录） | `%USERPROFILE%\.qoderwork\settings.json` | 历史兼容入口 |
| `kimi` | Kimi Code（CLI / Desktop） | `$env:KIMI_CODE_HOME\mcp.json` 或 `%USERPROFILE%\.kimi-code\mcp.json` | 无 |
| `pi` | Pi | `%USERPROFILE%\.pi\agent\mcp.json` | 无 |
| `oh-my-pi` | Oh My Pi | `%USERPROFILE%\.omp\agent\mcp.json` | 无 |
| `deepseek` | DeepSeek Harness | `$env:DSH_HOME\mcp.json` 或 `%USERPROFILE%\.dsh\mcp.json` | 当前版本可直接使用 `mcp.json` 挂载 `mcpServers`；若当前环境通过 `cordis.patch.yml` 使用 `@deepseek-ai/dsh-mcp-client`，也可按 Harness 插件格式登记 |
| `gemini-cli` | Gemini CLI | `%USERPROFILE%\.gemini\settings.json` | 与 `~/.gemini/config/mcp_config.json`（Antigravity）区分开 |
| `qwen` | Qwen Code | `$env:QWEN_HOME\settings.json` 或 `%USERPROFILE%\.qwen\settings.json` | 与其他设置共存 |
| `copilot` | GitHub Copilot CLI | `$env:COPILOT_HOME\mcp-config.json` 或 `%USERPROFILE%\.copilot\mcp-config.json` | 需带 `"type": "local"` |
| `droid` | Factory Droid | `%USERPROFILE%\.factory\mcp.json` | 需带 `"type": "stdio"` |
| `command-code` | Command Code | 优先已存在文件，否则默认：`%USERPROFILE%\.commandcode\mcp.json`（兼容 `.command-code\mcp.json`、`.cmdc\mcp.json`） | 支持 JSON 标准格式 |
| `prime-agent` | Prime Agent CLI | `$env:PRIME_AGENT_CODING_AGENT_DIR\settings.json` 或 `%USERPROFILE%\.prime\agent\settings.json` | 仅用户级配置生效 |
| `cline` | Cline | 1. `$env:CLINE_DATA_DIR\settings\cline_mcp_settings.json`<br>2. `%APPDATA%\<Editor>\User\globalStorage\saoudrizwan.claude-dev\settings\cline_mcp_settings.json`（Editor 为 `Code`、`Code - Insiders`、`VSCodium`、`Cursor`、`Windsurf`、`Positron`、`Antigravity`）<br>3. `%USERPROFILE%\.cline\data\settings\cline_mcp_settings.json` | 优先写入已检测到存在扩展目录的编辑器 |
| `roo-code` | Roo Code | `%APPDATA%\<Editor>\User\globalStorage\rooveterinaryinc.roo-cline\settings\mcp_settings.json`（同上 7 个编辑器） | 优先写入已存在扩展目录的编辑器 |
| `devin` | Devin | `%APPDATA%\devin\mcp_config.json` 或 `%USERPROFILE%\.config\devin\mcp_config.json` | 优先写入已存在的文件 |
| `minimax-code` | MiniMax Code | `%USERPROFILE%\.minimax\mcp.json` | 标准 `mcpServers` |

#### B. JSON 变体（OpenCode 系 / `mcp.servers` / `mcp_servers`）

| Client ID | 对应客户端 | Windows 配置文件路径 | JSON 结构要点 |
| --- | --- | --- | --- |
| `opencode` | OpenCode | `%USERPROFILE%\.config\opencode\opencode.json` | `{"mcp": {"agent-hud": {"type": "local", "command": ["<exe>", "--mcp", "--client", "opencode"]}}}` |
| `kilo` | Kilo Code | `%USERPROFILE%\.config\kilo\kilo.json`（或 `%APPDATA%\kilo\kilo.json`、`.config\kilo\opencode.json`） | 同上（`mcp` 键 + `"type": "local"` + `command` 数组） |
| `mimo-code` | MiMo Code | `$env:MIMOCODE_CONFIG` 或 `$env:MIMOCODE_HOME\mimocode.json` 或 `%USERPROFILE%\.config\mimocode\mimocode.json` | 同上（`mcp` 键 + `"type": "local"` + `command` 数组） |
| `teleagent` | TeleAgent | `%USERPROFILE%\.config\teleagent\opencode.json`（若存在 `teleagent.json` 则优先） | 同上（`mcp` 键 + `"type": "local"` + `command` 数组） |
| `zcode` | ZCode | `%USERPROFILE%\.zcode\cli\config.json` | `{"mcp": {"servers": {"agent-hud": {"type": "stdio", "command": "<exe>", "args": ["--mcp", "--client", "zcode"]}}}}` |
| `openclaw` | OpenClaw | `$env:OPENCLAW_STATE_DIR\openclaw.json` 或 `%USERPROFILE%\.openclaw\openclaw.json` | `{"mcp": {"servers": {"agent-hud": {"command": "<exe>", "args": ["--mcp", "--client", "openclaw"]}}}}` |
| `muse-code` | Muse Code CLI | `%USERPROFILE%\.config\muse\settings.json` | 顶层**必须**有 `"schema_version": 1`，且使用 `"mcp_servers"` 键：`{"schema_version": 1, "mcp_servers": {"agent-hud": {"command": "<exe>", "args": ["--mcp", "--client", "muse-code"]}}}` |

#### C. TOML 客户端（`codex`、`step-code`、`grok-cli`）

| Client ID | 对应客户端 | Windows 配置文件路径 |
| --- | --- | --- |
| `codex` | Codex（CLI / Desktop） | `%USERPROFILE%\.codex\config.toml` |
| `step-code` | Step Code Desktop | `%USERPROFILE%\.stepcode\config.toml`（或 `.step-code\config.toml`） |
| `grok-cli` | Grok CLI | `$env:GROK_HOME\config.toml` 或 `%USERPROFILE%\.grok\config.toml` |

配置片段：
```toml
[mcp_servers.agent-hud]
command = "E:\\agentgongztai\\Agent HUD\\bin\\agent-hud.exe"
args = ["--mcp", "--client", "<client-id>"]
```

#### D. YAML 客户端（`hermes`、`goose`）

1. **Hermes（`hermes`）** — `$env:HERMES_HOME\config.yaml` 或 `%USERPROFILE%\.hermes\config.yaml`：
```yaml
mcp_servers:
  agent-hud:
    command: "E:\\agentgongztai\\Agent HUD\\bin\\agent-hud.exe"
    args: ["--mcp", "--client", "hermes"]
```

2. **Goose（`goose`）** — `$env:GOOSE_PATH_ROOT\config\config.yaml` 或 `%APPDATA%\Block\goose\config\config.yaml`：
```yaml
extensions:
  agent-hud:
    enabled: true
    type: stdio
    name: agent-hud
    cmd: "E:\\agentgongztai\\Agent HUD\\bin\\agent-hud.exe"
    args: ["--mcp", "--client", "goose"]
    timeout: 300
```

---

### 第 4 步：安装后验证与可选接收通道

1. **刷新会话**：提示用户**重启客户端或新开一个会话**以重新加载 MCP Server。
2. **工具自检**：
   - 在 **Agent 工具 → 偏好设置** 中开启 **允许 Agent 预览 HUD 布局** 后，调用 `get_hud` 应返回当前布局与 `revision`。
   - 开启 **允许 Agent 互相发消息** 后，调用 `list_sessions` 应能看到本地会话列表；你自己的会话行一般显示 `me: true`，目标会话显示 `reachable: true`。
3. **补充发件身份识别（如单进程多会话）**：如果同一进程托管多个会话导致 `send_message` 报无法识别发件方，在该会话对应的 MCP 配置 `env` 中增加 `"AGENT_HUD_SESSION_ID": "<list_sessions 返回的你的会话 ID>"`。
4. **若还要接收别的智能体主动发来的消息**：
   - **Codex CLI / Desktop**：装完 MCP 即可直接接收。
   - **Claude Code CLI**：在 HUD 面板点 **准备 Claude 插件**，用 `claude --plugin-dir "<插件目录>"` 启动。
   - **DeepSeek / Pi / OpenCode**：在 HUD 面板点 **准备消息接收插件** 并按提示安装脚本。
   - **Cursor / TRAE / WorkBuddy / CodeBuddy / ZCode / Qoder 等**：在 HUD 中安装对应 Windows Hook。
   - **暂无主动推送通道的客户端**（如 Gemini CLI、Qwen Code、Cline、Roo Code、Hermes、Goose 等）：仍可作为主控端调用 `send_message` 给别的智能体派活，并通过 `get_replies` 拉取 1 小时内的回信。
