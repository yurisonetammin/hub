# Agent HUD 本地工具

## 项目工作台

启动 Agent HUD 后打开项目文件夹。在 **群聊** 右侧可邀请项目目录或关联 Git 工作树里的现有 Codex 对话。每个对话可以使用自己的群内名称。输入框可以发群消息，也可以选择成员并派活。派活需要在 **Agent 工具 → 功能开关** 开启 Agent 互发消息。

接收会话用 `workspace_report_result` 回传，参数为 `task_id`、`status` 和 `summary`。状态支持 `completed`、`failed`、`needs_input`。已打开的会话如果只能看到原 `send_message` 工具，可以用任务提示里提供的 `ws-…` 回复标记提交结果。选择成员旁的按钮可打开原 Codex 对话。关闭一张已经送达的任务卡会结束工作台的追踪。原对话里的停止操作由 Codex 处理。

### Agent 互派与指挥官

在群成员区选择指挥官、并发上限或暂停派活。把目标派给指挥官后，它可以和其他正在执行任务的成员一样，调用 `workspace_list_bots(task_id)` 查看可调用成员，再调用 `workspace_assign_task(task_id, member_id, prompt, request_id)`。每个子任务使用新的 UUID，同一请求重试时沿用原 UUID。发完子任务后结束当前回合，工作台会把已完成、失败或取消的子任务结果送回父会话。`workspace_get_task(task_id)` 可以查询子任务状态和已保存结果。旧会话如果还没加载这三个工具，请重新打开 MCP 会话。

「待你处理」集中显示问题、原对话审批、离线、失败和送达不确定。点「打开任务」跳回任务卡，点「打开原对话」可以处理审批或停止。离线且尚未发出的任务可以重试。取消父任务会一并取消其中尚未发出的子任务。已送达的任务可以结束工作台追踪，Codex 回合继续由原客户端控制。

打开 Git 仓库的根目录，在工作台右上角点 **Git 工作区 → 新建 worktree**。工作台从当前提交建独立分支，显示路径。复制路径到 Codex 打开，从原项目群邀请该工作区中的会话，任务会沿用该会话的实际工作目录。

### 托管会话

1. 在项目中选择 **托管会话 → 新建托管会话**，输入会话名，选择 **Codex** 或 **Claude Code**，再选项目目录或已有 Git 工作树。两种引擎沿用各自 CLI 的本机登录。使用 Claude Code 前，先在 Claude Code 中确认所选目录的项目信任。
2. 在会话里发送指令即可查看流式回复和工具活动。遇到审批时可选择 **仅本次允许** 或 **拒绝**。点击 **停止** 会中断当前回合。重新启动 Agent HUD 后，从同一项目选择原会话可继续。
3. 托管会话会自动加入当前群聊。从群聊输入框选择成员即可派活。托管会话执行群任务时可调用工作台 MCP 工具，子任务结果会续接到负责的原会话。 [Codex App Server](https://developers.openai.com/codex/app-server/) · [Claude Code CLI](https://code.claude.com/docs/en/cli-reference)

### 生图与生视频

1. 打开项目的 **生图与生视频 → 生成设置**，保存 Gemini API 密钥。界面保存的密钥进入 Windows 凭据管理器，也可通过启动环境中的 `GEMINI_API_KEY` 提供。工作台默认每天最多确认 20 个生图任务和 4 个视频任务，可在生成设置里调整。
2. 选择图片或视频，填提示词与画面比例，点击 **创建草稿**。需要从群聊派活时，先点击 **将生成专员加入群聊**，然后选择生图专员或视频专员。处理群任务的智能体也可调用 `workspace_draft_media` 提议生成，或调用 `workspace_list_media` 查询当前项目的草稿和产物。
3. 在草稿上点击 **开始生成 · 可能计费**，查看排队、生成和落盘状态。生成的图片可在工作台预览或作为本项目视频的首帧参考，MP4 通过 Windows 默认播放器打开。结果显示「结果未确认」时，先核对厂商侧状态再新建草稿。

图片使用 Gemini Nano Banana 3，视频使用 Gemini Omni 1.2 Flash，当前工作台视频固定为 720p、5 秒。生成文件保存在 Agent HUD 数据目录下的 `workspace-media`。 [Gemini 生图](https://aistudio.google.com/docs/image-generation) · [Gemini 视频](https://aistudio.google.com/docs/omni)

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
