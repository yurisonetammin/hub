# Agent HUD 本地工具

## 连接 MCP

1. 运行 Agent HUD，展开面板，点击顶部的 **Agent 工具** 图标。
2. 开启 **允许 Agent 互相发消息** 或 **允许 Agent 预览 HUD 布局**，按需要选择一个或两个开关。
3. 选择客户端，点击 **复制 MCP 配置**，把内容合并到客户端原有配置，再开一个新会话。Codex 使用 `config.toml`，Claude Code 用户配置使用 `~/.claude.json`，OpenCode 使用 `opencode.json`。
4. Claude Code 要接收消息时，在同一面板点击 **准备 Claude 插件**，再用 `claude --plugin-dir "<面板显示的插件目录>"` 启动会话。
5. DeepSeek Harness、Pi 和 OpenCode 可以用 **准备消息接收插件** 获取文件和配置。DeepSeek 把生成的片段合并到 `configPath`，Pi 和 OpenCode 将 `file` 放到 `installPath`，然后重启相应客户端。Cursor、TRAE、WorkBuddy、CodeBuddy、ZCode、Qoder 和 Kimi 使用 HUD 已收到的会话 Hook，在该会话下一次完成时取走排队消息。

`list_sessions` 显示可用的会话、发送路径以及当时的可达状态。`list_models` 显示可用的启动模型。`send_message` 默认排队，当前拥有者支持时可用 `delivery: "steer"` 把文字交给执行中的回合。`start_session` 使用 `list_sessions` 里公布的客户端和目录。`list_sent_messages` 查询本会话的发送回执。收到「未确认」时，先看记录与会话，避免重复提交同一条消息。

同一 OpenCode 2 进程持有多个会话时，可在该会话的 MCP 环境中将 `AGENT_HUD_SESSION_ID` 设为 `list_sessions` 返回的 ID，帮助 HUD 识别发件会话。

## 预览 HUD 布局

先调用 `get_hud` 读取版本号、面板组件和示例。将完整 `layout` 或一组 `edit` 连同 `revision` 发给 `draft_hud`。通过 `layout.panels.live` 和 `layout.panels.ledger` 可在行、列、网格里组合原生区块、文本、时钟、配额、余额、指标和图表。`repeat` 可按会话、额度窗口或账户余额重复渲染子组件，`field` 可读取当前条目的字段。

`edit` 支持 `insert`、`move`、`replace`、`remove` 和 `reset`。每步使用稳定节点 ID，`index` 从 0 开始。默认树、字段及样式取值可从 `get_hud` 返回的 `catalog` 读取。工具权限、提问、计划和回复提醒仍由实时页直接展示。

使用 `get_hud_screenshot` 可以获得 WebView 的 PNG，传入 `tab: "ledger"` 可直接查看账本草稿。截图使用示例数据并遮盖自定义文字。Agent 调用 `finish_hud_edit` 后，用户可以在面板里选择 **保存** 或 **丢弃**。

## 从剪贴板或浏览器发送

将文字或截图粘贴到 **Agent 工具 → 发送到会话**，选择目标并点击 **发送**。图片保存为本地 PNG，消息附上文件路径。图片在保留七天后，于下次启动时清理。

启用 HUD 全局快捷键后，按 **Alt+Shift+V** 可直接将当前剪贴板导入发送草稿。也可在 **Agent 工具**开启复制提醒。后续复制文字或图片时，HUD 会显示剪贴板按钮，点击后才读取内容。

Chrome 和 Edge 可以在扩展管理页面启用开发者模式，然后选择 **加载已解压的扩展程序**，指向此仓库下的 `apps/browser-extension`。在 HUD 里复制 Inspector 连接信息，将地址和令牌填入扩展设置。点击浏览器工具栏的扩展图标即可拾取元素。按住 Shift 拖选区域，按住 Alt 拖动添加标注，按 Enter 打开 HUD 草稿。开发环境已在 DOM 中提供源码位置时，草稿会带上对应文件或行号。

## 账户和中转站

在 **账本 → 中转站** 可手动添加 HTTPS 中转站，选择服务类型、填入 API 密钥并保存。自定义接口还可指定余额路径、JSON 字段和换算单位。

在账本的账户区域可以打开厂商登录窗。Cursor 登录成功后，HUD 可用该窗口的会话刷新配额。WorkBuddy、TRAE 和 Qoder 的配额仍使用各自客户端授予的会话，需要在相应客户端完成授权。

## 在独立 worktree 验证

PowerShell 里可将 `AGENT_HUD_DATA_DIR` 设为一个绝对路径，再启动新 worktree 的 HUD。一起验证 MCP 时，从同一环境启动 MCP 客户端。每个数据目录有独立的窗口实例锁、Hook 管道、MCP 管道和设置。
