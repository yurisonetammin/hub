# Agent HUD Windows 智能体互发消息与自学习说明书

> 适用版本：Agent HUD v0.1.1+（Windows 5 路线全量版）
> 相关文档：[Agent MCP 安装指南](agent-mcp-install-guide.zh-CN.md) · [Agent Tools 说明](agent-tools.md)

---

## 一、如何让别的 Agent 做到互发消息？是让它们自己学吗？

**核心结论：是的——不需要手动改每个 Agent 的系统提示词或写复杂调度代码，Agent HUD 通过“三层自学习机制”让智能体自己学会发现会话、发消息、等回信与核对回执：**

1. **第一层：MCP 工具 Schema 自描述（零配置自动生效）**
   - 当任何支持本地 stdio MCP 的客户端接入 `agent-hud --mcp --client <id>` 后，客户端启动时会自动拉取 `tools/list`。
   - Agent HUD 的 6 个消息工具（`list_sessions`、`send_message`、`start_session`、`list_models`、`list_sent_messages`、`get_replies`）会在描述文本和 JSON Schema 中**根据用户当前偏好动态注入行为规范**（例如 `replies` 策略、`steerOnOwn` 权限、`request_id` 幂等规则等）。
   - 收件方收到的消息正文首尾也会附带 HUD 注入的协议头与回信提示（例如 `reply_to: m-xxx`），收件 Agent 读到后会自动知道该调 `send_message(reply_to=...)` 回信。

2. **第二层：`agent-hud-messaging` 技能包（随 HUD 一键安装写入）**
   - 在 Agent HUD 设置页点击一键安装 MCP 时，HUD 会自动把内置技能文件 `agent-hud-messaging/SKILL.md` 写入对应客户端的技能目录（如 `~/.claude/skills/agent-hud-messaging/SKILL.md`、`~/.cursor/skills/agent-hud-messaging/SKILL.md` 等）。
   - 支持 Skills 的客户端在需要跨会话协作时会自动加载这份 4 步工作流。

3. **第三层：直接发一段“自举提示词”（针对不自动加载 Skills 或自定义 MCP 客户端）**
   - 如果某个智能体不使用 `SKILL.md` 目录，或者刚接好 MCP 需要它立刻学会互发协作，直接把下方提示词发给它即可。

### 可直接复制给任意 Agent 的“互发消息自举提示词”

```text
你已接入名为 `agent-hud` 的本地 MCP 服务，可用它与同一台 Windows 电脑上的其他智能体会话协作：
1. 先调用 `list_sessions` 查看在线会话（关注 `id`、`client`、`cwd`、`status`、`reachable`、`steerable`、`me`）以及可用的 `startFolders`。
2. 如需向已有会话派活，调用 `send_message(to=<id>, text=<完整指令>, require_reply=true)`；如需新开会话，先确认 `startFolders`，再调用 `start_session(client=..., text=..., folder=...)`。仅当用户明确要求且 `steerable=true` 时才使用 `delivery="steer"`。
3. 收到别人发来的 `[Agent HUD · from ... · <id>]` 消息并完成后，务必调用 `send_message(reply_to=<id>, text=<结果说明>)` 回复，即便只是告知“已完成”。
4. 如果当前客户端没有主动推送通道（半双工终端/扩展），发完带 `require_reply=true` 的消息后稍作等待或先做本地工作，再调用 `get_replies()` 拉取对方回信（保留 1 小时）。若发送结果返回不确定（`delivered: null`），先调 `list_sent_messages` 核对，重试时复用同一 `request_id`。
```

---

## 二、Windows 全 5 条互发路线架构与客户端矩阵

Agent HUD 现在在 Windows 上按客户端能力提供 5 条投递路线，支持按卡片在设置页单独固定（Pinned Route）或保持自动择优：

### 路线 1：家族扩展插件 & Stop Hook 完成钩子
- **OpenCode / Pi 家族双向接收插件（`delivery-addon`）**
  - **OpenCode / Kilo Code / MiMo Code**：复用兼容插件 `opencode.js`（同时导出 `default` 与命名导出 `AgentHUDDelivery`），通过 `client.session.promptAsync` / `ctx.session.prompt` 实现活跃会话秒级排队投递与工具调用溯源。
  - **Pi / Oh My Pi / Step Code**：复用扩展脚本 `pi.ts`（兼容 `agent_settled` 与 `agent_end` 事件），支持空闲时自动通过 `pi.sendUserMessage` 投递新任务。
  - 配置方式：在 HUD「Agent 工具 → MCP」中选择对应客户端，点击 **准备消息接收插件**，按返回的路径复制到客户端插件/扩展目录并重启即可。
- **Windows 完成钩子队列（`completion-hook`）**
  - 已接入：`Cursor`、`TRAE`、`TRAE CN`、`ZCode`、`WorkBuddy`、`CodeBuddy`、`CodeBuddy CN`（新增一键 JSON Hook）、`Kimi Code CLI`（新增 `config.toml` TOML Hook 写入）、`Qoder`、`Qoder CN`、`Qoder Work`、`Gemini CLI`（`AfterAgent`）、`Qwen Code`、`GitHub Copilot`（`agentStop`）、`Factory Droid`、`Devin`、`Goose`。
  - 工作原理：发送的消息先进入私密邮箱队列，待目标会话下一轮回答结束触发 `Stop / AfterAgent / agentStop` 时，由 `agent-hud-hook.exe` 自动向 stdout 输出对应客户端约定的 JSON 续接指令，驱动会话无缝执行下一轮。

### 路线 2：ACP（Agent Client Protocol）标准协议接入
- 适用客户端：`Antigravity CLI`（`agy acp --app-data-dir antigravity-agent-hud`，要求 `agy >= 1.5.22`）、`Gemini CLI`（`gemini --experimental-acp`）、`Qwen Code`（`qwen --acp`）、`Muse Code CLI`（`muse acp`）、`Prime Agent CLI`（`prime-agent --mode acp`）。
- 能力特性：
  - HUD 可直接通过 `start_session` 启动并持有隔离的 ACP 会话，记录归属笔记（`acp-sessions/`），防止接管桌面/IDE 原有对话。
  - 支持活跃回合内继续排队（`session/prompt`）以及直接从 HUD 中断运行中的回合（`session/cancel`）。
- **Antigravity 实验性开关**：
  - 默认遵循 `F_VENDOR_OFF` 关闭。
  - 在 HUD「Agent 工具 → 消息设置」开启 **Antigravity 消息投递（实验性）** 后：
    - **Antigravity CLI 会话**：优先走 ACP 隔离驱动（`agy >= 1.5.22`）。
    - **Antigravity IDE / Desktop 已有对话**：支持走本地语言服务器 RPC（`SendUserCascadeMessage`）直接投递。

### 路线 3：原生网关 / 跨会话命令 / CLI 续接（`cli-native`）
- **OpenClaw**：优先探测本机 `~/.openclaw/openclaw.json` 中配置的本地 Gateway 端口（默认 `18789`）发起本地环回 HTTP 投递；若 Gateway 未启动则回退到 `openclaw agent --session-id <id> --message <text>`。
- **Muse Code CLI**：即使会话正在运行，也可直接调用 `muse session-message send --target <id> --json` 跨会话送达。
- **CLI 会话续接（Resume）**：支持 `Grok CLI`（`grok -r <id> -p`）、`Hermes`（`hermes --resume <id> -z`）、`Step Code`（`step --session-id <id> -p`）、`Command Code`（`cmdc --resume <id> -p`）、`Factory Droid`、`GitHub Copilot`、`MiniMax Code`、`Prime Agent CLI`。
  - **防冲突保护**：除 Muse 实时跨会话命令外，其余 CLI 续接仅在会话处于**非运行状态**时执行；若会话正忙会明确拒绝，避免并发写坏终端会话。
  - **WSL2 透明兼容**：当目标会话的 `cwd` 位于 `/...` 或 `\\wsl.localhost\...` 时，自动通过 `wsl.exe --cd <linux_cwd> -- <cli>` 转发到对应发行版执行。

### 路线 4：VS Code / IDE 扩展伴生桥接（`agent-hud.vscode-bridge`）
- 适用客户端：**Cline**（`saoudrizwan.claude-dev`）、**Roo Code**（`rooveterinaryinc.roo-cline`）、**VS Code 版 Kilo Code**（`kilocode.kilo-code`）。
- 实现原理：扩展宿主内部运行独立 VS Code 插件 [extensions/vscode-bridge/](../extensions/vscode-bridge/README.md)，按工作区维度向 `%APPDATA%\AgentHUD\mcp\addons\<client>\sessions\` 定时签到，并通过原子 `.claim` 锁轮询投递消息，调用目标扩展暴露的 `sendMessage` / `startNewTask` API。
- 安装方式：
  - 方法 A：在 HUD「Agent 工具 → MCP」选择 `cline`、`roo-code` 或 `kilo`，点击 **安装 VS Code 伴生扩展**，随后在 VS Code 执行 `Developer: Reload Window`。
  - 方法 B：运行仓库脚本：
    ```powershell
    powershell -ExecutionPolicy Bypass -File scripts\install-vscode-bridge.ps1 -Editor vscode
    ```

### 路线 5：无推送通道客户端的通用半双工兜底（`get_replies`）
- 对于任何尚未配置接收插件/Hook/扩展的客户端（例如 `TeleAgent`、只开启了 MCP 的纯终端客户端等）：
  1. 只要它在 MCP 启动命令中携带 `--mcp --client <id>`（建议同时配置环境变量 `AGENT_HUD_SESSION_ID=<自定义会话ID>`），即使它没有任何 Hook 或日志监听文件，HUD 也会自动为其注册临时主控身份，**允许直接调用 `send_message` / `start_session`** 给 Codex / Claude / DeepSeek 等已接入客户端派活。
  2. 被叫方调用 `send_message(reply_to=...)` 回信时，HUD 会自动识别发起方没有主动推送通道，将回信以 `awaiting_pickup` 状态安全暂存 **1 小时**。
  3. 发起方随时调用 **`get_replies()`** 即可无损取回全部回信（断线重连后也可按 `since` 幂等重读）。

---

## 三、常见问题排查
1. **提示 `"Agent HUD could not identify your session"`**
   - 确认客户端的 MCP 启动参数包含 `--mcp --client <你的client_id>`（建议在 HUD 设置页一键安装而非手写漏参数）。
   - 如需跨会话稳定标识身份以接收 `get_replies`，在客户端 MCP `env` 中追加 `"AGENT_HUD_SESSION_ID": "<稳定标识>"`。
2. **Codex / Claude 修改或升级 `agent-hud.exe` 后工具短暂失连**
   - 旧会话持有原 `--mcp` 子进程，请在客户端内**新建一个会话**或重启客户端窗口以拉起新版 `--mcp` 进程。
3. **Antigravity CLI ACP 提示版本过低**
   - 代码要求 `agy >= 1.5.22`。若本机为旧版（例如 `1.5.18`），ACP 启动会明确拦截并提示升级，或仅对桌面/IDE 现有会话使用本地 RPC。
