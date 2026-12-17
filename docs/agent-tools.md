# Agent HUD 本地工具

## 项目工作台

v0.1.2 根据窗口宽度调整默认布局。宽度达到 1280px 时展开四区，960–1279px 时默认收起检查器，低于 960px 时同时收起项目栏。窄轨上的调色板可切换黑曜棱镜、宋韵溪山和霓虹夜城，也可独立关闭背景图。

### 从 HUD 处理工作

1. 点击活跃 Agent 的图标查看它的额度。单个产品多开时合并图标，最后一个实例关闭后移除。
2. 审批前核对项目、任务、命令和目录。普通请求可选“允许一次”或“拒绝”。需要填写答案或补充字段时，选择“回到原会话”。
3. “已送达”表示客户端收到决定，“已继续”需要同一轮次的新输出。回执未知时先核对原会话，避免重复执行。
4. 完成卡可标为已读或返回原会话。任务标题摘自本轮输入，摘要来自本轮最后一条助手消息或错误详情。摘要不能代替测试和文件审查。

### 工作台区域
- **最左 `52px` 图标窄轨**：顶部为 `+` 快速新建与 5 项模式切换（会话 / 协作编排 / 媒体 / 工具 / 远程与交接），底部集中展示多 Agent 实时配额圆环、语言与明暗主题切换。
- **可折叠项目分组侧栏**：按项目目录折叠展示托管会话与子会话委派（`children`），按引擎胶囊筛选，并在待审批项目旁显示橙色待处理计数角标。
- **中间聚焦对话舞台**：集中展示右对齐蓝色用户消息、可折叠工具调用摘要与内嵌暗色圆角批准/拒绝交互卡；底部统一输入框支持多图附件、模型/推理深度/沙箱等级实时切换（`update_prefs`）与运行中 `Steer`/队列发送。
- **右侧 4 Tab 检查器**：支持切换 **时间线**（跨智能体 SVG 泳道图、全部/互发/出错过滤及原消息跳转）、**任务**（群组编排与策略）、**改动**（Diff 审查）与 **文件**（工作区文件浏览）。

在 **协作编排** 模式下，可在团队区邀请项目目录或关联 Git 工作树里的已有会话，或新建托管会话。每个成员可使用自己的群内名称；输入框支持 `@` 引用与 `/` 命令，选定成员即可派活（需在 **Agent 工具 → 功能开关** 开启 Agent 互发消息）。

接收会话用 `workspace_report_result` 回传，参数为 `task_id`、`status` 和 `summary`（支持 `completed`、`failed`、`needs_input`）。已有会话若仅保留旧工具，可用任务提示中的 `ws-…` 标记提交结果。关闭已送达的任务卡会结束工作台追踪。

### Agent 互派、指挥官与编排

在群成员区可配置指挥官、自定义指挥官提示词、并发上限（1–16）、暂停派活、成员改名/归档与内置角色绑定。指挥官或成员在执行群任务时可调用 `workspace_list_bots`、`workspace_assign_task`、`workspace_get_task`、`workspace_write_note`、`workspace_read_note`、`workspace_memory_search` 等工具；支持多候选隔离 Worktree **Fan-out 竞速**对比 Diff/成本并一键采纳合并，以及带人工审批闸门（Human Gate）的持久化 **DAG Workflow**。

**待你处理（Inbox）** 集中展示原对话权限审批（支持按会话/项目记住非高危放行与填写拒绝原因）、问答、计划确认、Workflow 闸门与生图确认。**触发器** 支持仅针对只读 Codex 会话配置 Cron 定时巡检与冷却配额；**GitHub** 面板支持通过 `gh` CLI 浏览 Issue/PR 并一键选择引擎在独立 Worktree 启动排查。

### 托管会话、交付与跨端远控

1. 在项目中选择 **托管会话 → 新建托管会话**，选择 **Codex**、**Claude Code** 或 **Antigravity ACP**（支持切换模型与跨引擎上下文交接），指定项目目录或新建 Git Worktree（自动执行 `.cmd` 无黑框依赖初始化并支持内嵌 ConPTY 终端）。
2. 会话支持运行中 **Steer**（实时引导）与排队、多图输入、多会话分屏网格（`ManagedGrid`）与看板（`KanbanView`）；每轮前后自动生成与支持手动创建 **Checkpoint** 时光机回滚点，**Diff** 面板支持行内批注回流与一键 Commit/Push/PR。
3. **记忆与 Skills**：支持项目记忆自动注入（团队共享 `.agent-hud/memory/` 或个人私有目录）与 `topics/*.md` 检索；支持全局与项目级 `.agents/skills`/`.claude/skills` 开关与已完结任务一键蒸馏保存为 `SKILL.md`。
4. **远程控制台（默认关闭）**：工作台 **远程与交接** 视图提供默认仅绑 `127.0.0.1` 的 HTTPS+WSS 安全网关（扫码配对、高危审批默认拦截、即时吊销设备）。本地 Web/PWA 控制台同步套用暗色四区布局（`≥900px` 桌面四栏、窄屏自适应抽屉，严格遵循 Strict CSP 零内联脚本/样式），暴露 `/timeline`、`/files` 与 `/chat/prefs` 接口（未开启高危放行时远程拦截切换 `danger-full-access`），并集成 SSH 只读 Git 巡检与可选零知识 E2EE 中继信封。

### 生图与生视频

1. 打开 **生图与生视频 → 生成设置**，配置 Gemini 或 OpenAI-compatible 供应商密钥（存入 Windows 凭据管理器）与每日配额上限。
2. 支持从本地文件/剪贴板上传参考图（PNG/JPEG/WebP），配置模型、分辨率、时长与批量出图（1–4 张）；确认计费后执行排队生成。
3. 画廊支持通过本地受鉴权 HTTP Range 流原位播放 `<video controls>`，并支持将产物安全导出至项目目录，同时自动向指定编码成员派发附带相对路径与宽高信息的通知任务。

### 移除项目

打开项目后，点击标题栏的垃圾桶，再确认 **移除项目**。正在派送任务、运行托管回合或跟踪已提交生成请求时，先等待相关操作结束。确认后清除工作台的项目、房间、任务及会话索引。源文件夹、Git 工作树、原始客户端会话和生成文件仍可从各自的原路径访问。

## 连接 MCP

1. 运行 Agent HUD，展开面板，点击顶部的 **Agent 工具** 图标。
2. 开启 **允许 Agent 互相发消息** 或 **允许 Agent 预览 HUD 布局**，按需要选择一个或两个开关。
3. 在 **MCP** 页签的 **一键配置** 中找到目标客户端点击 **安装**（已支持 38 个客户端配置入口，涵盖 JSON / TOML / YAML 全格式）；如需手动合并，也可在下方 **手动配置** 选择客户端点击 **复制 MCP 配置**，把内容合并到客户端原有配置，再开一个新会话。Codex 使用 `config.toml`，Claude Code 用户配置使用 `~/.claude.json`，OpenCode 使用 `opencode.json`。
4. Claude Code 要接收消息时，在同一面板点击 **准备 Claude 插件**，再用 `claude --plugin-dir "<面板显示的插件目录>"` 启动会话。
5. DeepSeek Harness、Pi 和 OpenCode 可以用 **准备消息接收插件** 获取文件和配置。DeepSeek 把生成的片段合并到 `configPath`，Pi 和 OpenCode 将 `file` 放到 `installPath`，然后重启相应客户端。Cursor、TRAE、WorkBuddy、CodeBuddy、ZCode、Qoder 和 Kimi 使用 HUD 已收到的会话 Hook，在该会话下一次完成时取走排队消息。

`list_sessions` 显示可用的会话、发送路径以及当时的可达状态。`list_models` 显示可用的启动模型。`send_message` 默认排队，当前拥有者支持时可用 `delivery: "steer"` 把文字交给执行中的回合。`start_session` 使用 `list_sessions` 里公布的客户端和目录。`list_sent_messages` 查询本会话的发送回执。收到「未确认」时，先看记录与会话，避免重复提交同一条消息。

同一 OpenCode 2 进程持有多个会话时，可在该会话的 MCP 环境中将 `AGENT_HUD_SESSION_ID` 设为 `list_sessions` 返回的 ID，帮助 HUD 识别发件会话。

可以让 Agent 读取这份文档或专门的自安装手册 [agent-mcp-install-guide.zh-CN.md](agent-mcp-install-guide.zh-CN.md) 并安装自己客户端的 MCP 配置。授权它编辑配置后，优先使用客户端的安装命令，或只合并 `agent-hud` 这一项，保留其他服务器。Windows 上的 Codex 可以先用 `codex mcp get agent-hud` 检查是否已接入。首次接入时，按实际安装路径运行下面的命令。

```powershell
codex mcp add agent-hud -- 'E:\agentgongztai\Agent HUD\bin\agent-hud.exe' --mcp --client codex
```

在 HUD 的 **Agent 工具 → 功能开关** 打开需要的权限，然后重新打开客户端会话。布局权限用 `get_hud` 验证。互发消息用 `list_sessions` 验证，当前会话应显示 `me: true`，目标会话应显示 `reachable: true`。客户端能加载 MCP 与它有可用的消息接收渠道是两项独立能力。

## 预览 HUD 布局

先调用 `get_hud` 读取版本号、面板组件和示例。将完整 `layout` 或一组 `edit` 连同 `revision` 发给 `draft_hud`。通过 `layout.panels.live` 和 `layout.panels.ledger` 可在行、列、网格里组合原生区块、文本、时钟、配额、余额、指标和图表。`repeat` 可按会话、额度窗口或账户余额重复渲染子组件，`field` 可读取当前条目的字段。

`edit` 支持 `insert`、`move`、`replace`、`remove` 和 `reset`。每步使用稳定节点 ID，`index` 从 0 开始。默认树、字段及样式取值可从 `get_hud` 返回的 `catalog` 读取。工具权限、提问、计划和回复提醒仍由实时页直接展示。

使用 `get_hud_screenshot` 可以获得 WebView 的 PNG，传入 `tab: "ledger"` 可直接查看账本草稿。截图使用示例数据并遮盖自定义文字。Agent 调用 `finish_hud_edit` 后，用户可以在面板里选择 **保存** 或 **丢弃**。

## 从剪贴板或浏览器发送

将文字或截图粘贴到 **Agent 工具 → 发送到会话**，选择目标并点击 **发送**。图片保存为本地 PNG，消息附上文件路径。图片在保留七天后，于下次启动时清理。

目标选项显示对话名、项目名和客户端。Codex 使用侧栏名称。可识别的项目优先显示 Codex 中设置的名称，其余会话可显示工作目录名。改名后可以点击发送区域的刷新按钮重新读取。

启用 HUD 全局快捷键后，按 **Alt+Shift+V** 可直接将当前剪贴板导入发送草稿。也可在 **Agent 工具**开启复制提醒。后续复制文字或图片时，HUD 会显示剪贴板按钮，点击后才读取内容。

Chrome 和 Edge 可以在扩展管理页面启用开发者模式，然后选择 **加载已解压的扩展程序**，指向此仓库下的 `apps/browser-extension`。在 HUD 里复制 Inspector 连接信息，将地址和令牌填入扩展设置。点击浏览器工具栏的扩展图标即可拾取元素。按住 Shift 拖选区域，按住 Alt 拖动添加标注，按 Enter 打开 HUD 草稿。开发环境已在 DOM 中提供源码位置时，草稿会带上对应文件或行号。

## 账户和中转站

在 **账本 → 中转站** 可手动添加 HTTPS 中转站，选择服务类型、填入 API 密钥并保存。自定义接口还可指定余额路径、JSON 字段和换算单位。

在账本的账户区域可以打开厂商登录窗。Cursor 登录成功后，HUD 可用该窗口的会话刷新配额。WorkBuddy、TRAE 和 Qoder 的配额仍使用各自客户端授予的会话，需要在相应客户端完成授权。

## 在独立 worktree 验证

PowerShell 里可将 `AGENT_HUD_DATA_DIR` 设为一个绝对路径，再启动新 worktree 的 HUD。一起验证 MCP 时，从同一环境启动 MCP 客户端。每个数据目录有独立的窗口实例锁、Hook 管道、MCP 管道和设置。
