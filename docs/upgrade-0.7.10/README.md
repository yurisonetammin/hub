# Agent HUD Windows 升级任务书

**2026-12-17　｜　交给开发与验收 Agent　｜　Windows x64 · Tauri 2 / Rust / React 19**

**首版验收场景**　我只开 Codex 时 HUD 只有 Codex。点它就能看额度。它等我决定时，在边栏点一次批准，原轮次继续工作。完成后边栏出现结果，点一下就回到正确会话。关闭最后一个实例后，图标消失，结果仍可找回。

[交互原型](preview.html)　·　[活跃图标与额度](presence.md)　·　[批准与完成回执](hud.md)　·　[五版上游差异与源码](upstream.md)　·　[复测与验收用例](verification.md)　·　[原始测量](baseline.json)

**v0.1.2 已交付第一阶段代码。** [接手 Agent 请先读本版任务清单](next.md)。以下保留分阶段设计、估时和目标，未完成的验收以清单为准。原型为设计样例，发布版渲染截图使用隔离数据。

**转交方式**　可直接把本目录交给接手者，先读本页，再用浏览器打开同目录的 preview.html。关闭模拟实例可观察图标消失。点击额度环后返回待办，点“仅本次允许”可观察回执、继续和完成。离线包不含项目源码，复跑测量和打开源码相对链接时请把目录放回仓库 docs 下，保留 upgrade-0.7.10 目录名。

![边栏在当前编辑环境内展示等待批准的原请求](screens/hud.png)

## 01　给接手 Agent 的第一条指令

> 从 v0.1.2 或其后续分支开始，先执行 [H0 集成复测](next.md)，验证“活跃实例 → 点击额度 → 单次批准 → 同轮输出 → 结果卡 → 原会话”。保留三主题和既有用户改动。当前验证跳过 Antigravity，不启动或探测该客户端。未验收能力单列，记录复现步骤、截图与回退方式。

### 工作基线

- 本仓库发布基线为 [v0.1.2](https://github.com/yurisonetammin/hub/releases/tag/v0.1.2)，包含三主题资源、审批与活跃状态、工作台和恢复保护。
- 上游依据为 [v0.7.6](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.6)、[v0.7.7](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.7)、[v0.7.8](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.8)、[v0.7.9](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.9)、[v0.7.10](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.10)。按行为移植，版本号独立。本地已有 [0.7.5 任务书](../windows-v0.7.5-port-task-book.zh-CN.md)、[工作台任务书](../workspace-10d-upgrade-task-book.zh-CN.md) 和 [客户端能力说明](../windows-hud-client-capabilities.zh-CN.md)。
- 常驻 HUD 承担“还开着谁、谁等我、如何决定、最新结果”。工作台负责完整对话、协作、审查、交接和交付。Web Remote 独立授权。上游浏览器的四栏布局仅作工作台参考，不塞进桌面边栏。
- 默认 1200×780 的离线样例中，对话宽度 916px，待审批时记录高度 429px。近期及历史定位的复测见[本版记录](next.md)。历史测量保留在 baseline.json。

## 02　排期与职责

估算为熟悉本仓库的开发人日，包含单包自动化，不含真实客户端外部等待。先打通第一阶段的桌面主路径。不需要把其他阶段全部做完才交付。每行的依赖表示合入次序，可由不同开发者使用模拟数据先做界面。

| 阶段 | 任务与建议负责人 | 前置条件 | 估算 | 交付门槛 |
| --- | --- | --- | ---: | --- |
| 一 · P0 | H0p Windows 实例观测、图标和单 Agent 额度 · 平台＋HUD | 先确定存活证据 | 3–5 | L01–L09 |
| 一 · P0 | H0a–c 托管桥接、决策回执、结果卡 · Rust 宿主＋HUD | 与 H0p 共用产品 ID，决策独立发布 | 5–8 | H01–H11 |
| 一 · P0 | F0 恢复与消息历史保护、F1 草稿隔离 · 数据＋编辑器 | 独立临时仓库、小型假数据 | 3–5 | F0、F1 |
| 一 · P0/P1 | F2 对话布局、首跳定位 · 工作台 | H0 定义跳转目标 | 2–4 | F2、H12 |
| 二 · P1 | F3 主区 Diff 与时间线、P1 性能 · 审查＋数据 | F2 布局稳定 | 5–8 | F3、P1 |
| 二 · P1 | H1 消息与诊断、M0 持有者和投递 · 消息总线＋HUD | H0、F0 | 5–8 | M0、H1 |
| 二 · P1 | H2 悬浮样式、设置与 Windows 稳定性 · 平台＋设置 | H0p、H0c | 3–5 | H2 |
| 三 · P1 | M1 原币计价、D1 交付中心 · 账本＋工作台 | F0、F3、H0 终态协议 | 6–10 | M1、D1 |
| 三 · P1 | D2 任务依赖和 D3 智能交接 · 协作 | H0、F2，可在 D1 前先做只读预览 | 5–8 | D2、D3 |
| 四 · P2 | D4 公平竞速 · 执行与 QA | D1、M1、工作树保护 | 3–5 | D4 |
| 四 · P2 | A1 归档、R1 远程补齐、C1 新适配 · 分客户端拆包 | H0、M0，远程另验权限 | 逐客户端估算 | A1/R1/C1 |

**分工约定**　平台负责人提供实例事实。Rust 宿主负责人独占决定路由、事件标识和命令注册。HUD 负责人改悬浮条与抽屉。工作台负责人维护路由、断点和正文布局。数据负责人独占数据库版本、迁移顺序及账本回填。QA 维护固定样例和匿名化证据。`lib.rs`、`types.ts`、协议、三语文案和 migrations 由对应负责人统一合入。首批可以由同一个 Agent 顺序完成。

## 03　第一阶段具体做法

### H0p　只收集人真正打开的实例

执行 [图标与额度任务卡](presence.md)。用实例表替代从额度和历史推断常驻图标。先做 Codex 桌面/CLI 与 Claude Code 模拟实例，再扩展其他已验证客户端。一个产品多个实例计数合并，仅最后一个关闭时移除。无活动产品时允许零图标。显式点击按产品打开额度，不受悬停分组偏好限制。任务历史、账户和配置不随图标删除。

![点击单个 Agent 图标展示额度窗口、余量及重置时间](screens/quota.png)

### H0a–c　原地决定、原地看到结果

按 [宿主接口和回执状态机](hud.md) 做。接入 Tool、Question、Plan、Elicitation、Permissions，支持的原协议直接答复，不能写回的来源只定位原端。**必须先打通带真实协议形状的替身，之后接动画。** 需要决定、已送达、已继续、已结束是不同事实。任何结果未知都不自动重发。H0 完成时即使尚未开发交付中心，也能打开准确的原会话。

| 做决定 | 继续与完成 | 例外 |
| --- | --- | --- |
| [命令](screens/hud.png) · [问题](screens/question.png) · [计划](screens/plan.png) | [等回执](screens/pending.png) → [原轮次继续](screens/running.png) → [收到完成](screens/done.png) | [只读需回原端](screens/fallback.png) · [全部关闭](screens/empty.png) |

### F0　保护用户文件和投递历史

- [恢复实现](../../apps/desktop/src-tauri/src/workspace/checkpoint_preview.rs) 已分开预览和确认，支持基线校验、同名冲突检查和重命名恢复。保持隔离演练与备份，继续验证多文件中途失败、符号链接和并发编辑。
- [mcp/journal.rs](../../apps/desktop/src-tauri/src/mcp/journal.rs#L118) 将不存在、不可读、过限、格式损坏分开。损坏优先保全原件，不可读时进入只读诊断，写新内容用临时文件原子替换。参考 [上游 journal_file](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/messaging/src/journal_file.rs)。不要因为找不到回执就自动补发。

### F1　防止串图、覆盖和误清空

- 复用 [workspaceApi.ts](../../apps/desktop/src/windows/workspace/workspaceApi.ts) 的活动草稿与按键分离的附件。保持已有存储键兼容。定义不可变发送快照 `room + chat + draftRevision + attachmentIds + requestId`。跟踪读图取消和附件移除，发送成功只清理相同目标且同版本的内容。不能根据正文相同就复用不同图片的请求号。
- [ComposerAssist](../../apps/desktop/src/windows/workspace/chat/ComposerAssist.tsx)、[UnifiedComposer](../../apps/desktop/src/windows/workspace/chat/UnifiedComposer.tsx) 与 [GroupStage](../../apps/desktop/src/windows/workspace/GroupStage.tsx) 共用编辑入口。文件栏在失焦前保存选区，按选区替换或光标插入，输入法组合结束后再执行，保留可撤销操作。去重按完整文件 token，不能用字符串包含关系。缩略图可单独移除。浏览器摘录等待目标就绪再落入对应草稿。

### F2　把对话和准确定位放在中间

![1200 宽专注对话，目标中栏 916px](screens/chat.png)

| 视口宽度 | 默认布局 | 用户主动展开时 |
| --- | --- | --- |
| ≥1280 | 足够宽时常驻四区。若剩余对话宽 <650px，检查器改为覆盖层 | 允许调整左右栏，按可用内容宽度约束 |
| 960–1279 | 1200px 示例用 52px 轨 + 232px 项目树 + 916px 对话。右栏默认关闭 | 时间线和文件按需弹出，审查替换主区，返回后还原滚动 |
| 720–959 | 主区优先，左右栏互斥。保留紧凑入口，允许隐藏轨道 | Esc 关闭并恢复焦点。打开侧栏不能把对话列挤成零 |

- 在 [WorkspaceWindow](../../apps/desktop/src/windows/workspace/WorkspaceWindow.tsx)、[shell.css](../../apps/desktop/src/windows/workspace/themes/shell.css)、[conversation.css](../../apps/desktop/src/windows/workspace/themes/conversation.css) 合作完成。在待审批或低高度时先移除装饰图占位，再压缩低频设置，超长命令只滚动卡片正文。按钮始终可达。三套主题共用布局与状态文字。[宋韵溪山](screens/song.png) · [霓虹夜城](screens/neon.png) · [860 宽](screens/narrow860.png) · [720 宽](screens/narrow720.png)。
- [workspace_window.rs](../../apps/desktop/src-tauri/src/standalone_windows/workspace_window.rs) 冷启 URL 和热窗事件统一生成带序号的目标。`WorkspaceWindow` 负责解析、切房间、关闭遮挡，`StageHost` 强制切到 group 子页。`GroupStage` 等目标挂载后只定位一次，期间暂停自动滚底。用户重新跟到底部才恢复。新目标覆盖旧目标，迟到快照不得抢回焦点。
- [store.rs](../../apps/desktop/src-tauri/src/workspace/store.rs#L102) 仅给最近 250 项。超出窗口时增加按任务取上下文的只读查询和“返回最新”。不要假定切对项目就能找到任务。原生客户端跳转和托管会话跳转分别验证。

## 04　第二阶段，审查、性能、消息和 HUD 打磨

### F3　Diff 与时间线

![主区文件与代码审查](screens/review.png)

[DiffPanel](../../apps/desktop/src/windows/workspace/views/DiffPanel.tsx) 保留快速预览，在主区打开完整改动。路径可复制，文件树和代码各自滚动。行评论绑定 `worktree + base + path + side + line + hunkHash`。文件或版本变动后提示评论可能过时。修改、提交、恢复、创建 PR 均须单独明确操作。

[timeline.rs](../../apps/desktop/src-tauri/src/workspace/timeline.rs) 已修最新页顺序。保持 `at + rowid` 的稳定顺序，用相同复合游标取更早任务。区分 [TimelineGraph](../../apps/desktop/src/windows/workspace/views/TimelineGraph.tsx) 客户端的最近九条、服务端的一页和全局总数。当前有些回复时间用 `at+1`，审批时间取查询时刻，父子创建时间差也被当作耗时。补真实时间源、稳定 eventId 和缺失标记。不可拿合成顺序值充当完成耗时。只在可见时轮询，回到列表保留筛选与锚点。

### P1　先削减请求和渲染，再调动画

[store/sidebar.rs](../../apps/desktop/src-tauri/src/workspace/store/sidebar.rs) 当前按项目读会话、按会话读子委派。改为固定批次，子任务按父项分区取最近 8 条，保留待批排序、折叠计数和无会话房间。对新查询记录 SQL 次数和查询计划。先测再加索引。慢项目枚举异步更新，不阻塞首屏。

[store/chats.rs](../../apps/desktop/src-tauri/src/workspace/store/chats.rs#L106) 首屏最多 350 条。为 `ChatStream` 增加向前分页和按消息 key 锚定的可变高度虚拟列表，工具块展开、图片加载不跳动。`ManagedGrid`、统计、会话、时间线和文件视图按宿主可见性暂停昂贵查询。窗口关闭、最小化和标签隐藏分别测试。不要停后台的决策接收、事件入库和限时处理。

### H1、M0　知道谁持有会话，知道消息是否送达

- 复用 [InspectorComposer](../../apps/desktop/src/components/InspectorComposer.tsx)、[Codex 路由](../../apps/desktop/src-tauri/src/mcp/clients/codex.rs)、[follow_up](../../apps/desktop/src-tauri/src/mcp/follow_up.rs) 和现有 journal。区分未送达、等待客户端、原端排队、投递未知、已接收和已开始。卡片按可用能力提供撤回、定位、重查、确认接管或交还。**原生队列不等于 HUD 能控制当前轮次**。
- 第一包做可见性与可靠回执，第二包做受控替换和一次性补投，第三包才做显式接管。按 [五版对照](upstream.md) 分清 24h、1h、最多 20 条的适用范围。Windows 不关闭外部程序，不改变其他会话。不支持的动作给原因，不能自动切路线重复发。维护明确的 Stop、Steer、取回能力表。
- 把未送达、缺插件、额度异常与最新交付放入 HUD 可找回的消息区。默认待决优先，通知去重，合并不影响单条身份。快捷键不得越过高风险校验。[现有热键路径](../../crates/hud-core/src/state/ledger_queries.rs#L51) 也要纳入 H0 的统一认领。

### H2　桌面 HUD 的其他功能

逐项移植 [HUD 附加能力表](presence.md) 的缺口，优先逐屏筛选、隐藏残留样式、拖动吸边、设置总览和可撤销重置，再完善统计跳转、透明材质与动画。`windows/settings/settingsNav.ts` 增加总览，显示待处理、采集健康、不可写回的具体原因和修复入口。`standalone_windows.rs` 的 Acrylic 失败时回退实色。`tray.rs` 与 `commands/screens.rs` 负责长驻和拔屏验证。保留用户的工作台主题选择。

## 05　第三阶段，完成结果、协作与交接

### M1、D1　任务交付中心

![交付清单与证据入口](screens/delivery.png)

- 沿用 [ledger/pricing.rs](../../crates/hud-core/src/ledger/pricing.rs)、[budget.rs](../../apps/desktop/src-tauri/src/workspace/budget.rs) 和 [budget_gate.rs](../../apps/desktop/src-tauri/src/workspace/store/budget_gate.rs)。逐调用记录原币、小数精度、价格规则版本和端点。按币种分别合计，旧美元预算兼容，新增人民币独立额度。历史折算无法还原时标为旧估算。当前同一原生会话的总成本只落在一个任务上，其他行的零不能解释为本次执行免费。
- 新增只读 `delivery.get(runId)`。建议用 `project / worktree / task / chat / turn / runId` 关联执行。保存开始基线、结束版本、变更归属、测试命令与退出码、报告、未解决项和有效 checkpoint 引用。运行开始前已有的用户修改单列，缺基线就标“归属未确认”。结果按 runId 幂等生成，重新执行新建记录。新表走 [migrations.rs](../../apps/desktop/src-tauri/src/workspace/store/migrations.rs) 增量迁移。
- 只有可校验的运行器结果才是测试证据。聊天说“已通过”只能当作摘要。缺报告显示未验证。任务完成、测试通过、可合并三个状态分开。结果卡一键打开交付，点击文件跳到 F3，恢复点只进入 F0 预览。

### D2　协作与阻塞

![逐任务展示依赖与需要处理的一步](screens/team.png)

复用 [KanbanView](../../apps/desktop/src/windows/workspace/views/KanbanView.tsx)、[WorkflowView](../../apps/desktop/src/windows/workspace/views/WorkflowView.tsx)、[workflow.rs](../../apps/desktop/src-tauri/src/workspace/workflow.rs) 与 [runs.rs](../../apps/desktop/src-tauri/src/workspace/workflow/runs.rs)。节点提供负责人、前置任务、状态、等待原因、下一可做动作和证据链接。区分委派父子关系和必须成功才能解锁的执行依赖。依赖解锁在后端原子完成，前端只呈现状态。失败、取消和审批门禁不能靠重绘解锁。阻塞项直达同一个 HUD 请求。

### D3　可预览的智能交接

![可选择上下文的交接清单](screens/handoff.png)

[HandoffDialog](../../apps/desktop/src/windows/workspace/HandoffDialog.tsx) 目前选择引擎和模型后直接调用 [handoff_room](../../apps/desktop/src-tauri/src/workspace/actions.rs)。将其分为 `handoff.preview` 与 `handoff.confirm`。预览复用 [handoff.rs](../../apps/desktop/src-tauri/src/workspace/handoff.rs) 的整理能力，不创建会话、不调模型。列出目标、上下文、已做改动、失败尝试、剩余任务、来源和目标权限差异。项目笔记逐项 opt-in，默认排除密钥、未发送草稿及未选图片。

确认绑定目标、选中内容摘要、源版本、权限上限和幂等号。源或目标变化重新预览。只创建一个带 `handoff_from` 的目标，原会话保留，发送失败可恢复。交接到新会话与原生会话接管使用不同入口。

## 06　第四阶段，方案竞速和按需扩展

### D4　同条件比较方案

![同一测试基线下展示每个候选的证据](screens/race.png)

本地 [FanoutForm](../../apps/desktop/src/windows/workspace/views/FanoutForm.tsx) 和 [board/fanout.rs](../../apps/desktop/src-tauri/src/workspace/board/fanout.rs) 已有共同 base、独立工作树、比较、采用和清理。主要新增评测记录，避免重复写调度器。固定提交、依赖锁、测试集合摘要、环境、时限和预算，独立保存每次运行退出码、用时、原币与改动量。候选修改了基准测试时由独立样例复核。缺失或环境不同标记不可比。

先看必过用例，再看未解决问题和人工审查，最后看时间与同币成本。只给出推荐，禁止自动合并。采用前复验目标分支、基线与干净状态。清理仅限当前组已登记且无未保存变更的工作树。

### A1、R1、C1　明确选择，不扩大默认范围

| 任务 | 怎么做 | 延后条件 |
| --- | --- | --- |
| A1 归档 | `store/members.rs` 和 `store/chats.rs` 区分成员隐藏、会话归档与外部状态。先做本地可逆归档、恢复、搜索、父子确认，再做客户端同步 | 有活动请求、影响工作树、无法确认客户端能力时不做隐式破坏操作 |
| R1 远程 | 在 `workspace/remote/views.rs`、`remote/api.rs` 和 `windows/remote/mobile/` 增加历史分页、项目归类、只读附件、请求状态一致性 | 不扩大默认共享，不绕过桌面审批。主动内容和脚本预览独立评审后再开放 |
| C1 客户端 | 按 [0.7.10 差异](upstream.md) 建 Alma、OpenCode 2、ZCode、Qoder、WorkBuddy、DeepSeek 的能力清单。复用现有识别和投递路线，每个能力用协议样本单独验证 | 缺真实环境标未测。禁止用安装记录冒充在线、用额度冒充可写、用模拟结果冒充实机通过 |

## 07　合入、回滚和验收

1. 首批先固定样例和事件契约，再并入存活选择器、决定路由、侧栏视图与跳转。处理中的请求只有一个后端写入者。新旧展示可只读对照，不能同时提交。通过 [L01–L09、H01–H12、F0–F2](verification.md) 后再交付。
2. 列表、交付和历史接口必须分页。表结构优先新增字段或新表，旧数据可读。跨阶段采用独立开关。回退新 UI 时保留旧的可用批准路径，不重放控制命令，不移除档案、日志或用户文件。实例检测失败时允许隐藏图标，并给出诊断入口。
3. 每包补中文、英文、日文，保留高风险拦截和现有本地权限。按项目脚本检查平台边界、文案、文件长度、类型和构建。原始基线见 [probe.cjs](probe.cjs)。所有实测与未测项分开记录。
4. 每个 Agent 回交一段简报，含任务编号、基于哪个版本、变更文件、命令与结果、通过的用例编号、失败/未测、界面截图和撤销步骤。原型里的金额、实例、命令与成功数字全部为示意。禁止据此宣称已在桌面运行。
