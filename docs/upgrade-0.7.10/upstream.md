# 上游 0.7.6–0.7.10 与本地 Windows 功能对照

[返回分阶段计划](README.md) · [复测与验收](verification.md) · [目标界面](preview.html)

对照日为 2026-12-16。上游取正式标签，先从 0.7.5 比较以覆盖 0.7.6 自身的改动。本地取 `main@5f8656d` 加当前未提交的三主题工作树。双方版本号独立。上游发布说明用来确认产品行为，标签源码用来找入口。本地标为“未见”仅表示在本次检索的入口未找到等效功能，不能据此宣称完全没有相关代码。没有安装上游程序。

| 发布说明 | 北京时间 | 发布目标 | 与前一版比较 |
| --- | --- | --- | --- |
| [0.7.6](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.6) | 2026-12-09 22:53 | [`f52483003`](https://github.com/jazzenchen/agent-hud-open/tree/v0.7.6) | [38 次提交](https://github.com/jazzenchen/agent-hud-open/compare/v0.7.5...v0.7.6) |
| [0.7.7](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.7) | 2026-12-10 03:50 | [`c3c9dbf43`](https://github.com/jazzenchen/agent-hud-open/tree/v0.7.7) | [20 次提交](https://github.com/jazzenchen/agent-hud-open/compare/v0.7.6...v0.7.7) |
| [0.7.8](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.8) | 2026-12-12 15:24 | [`53050957f`](https://github.com/jazzenchen/agent-hud-open/tree/v0.7.8) | [78 次提交](https://github.com/jazzenchen/agent-hud-open/compare/v0.7.7...v0.7.8) |
| [0.7.9](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.9) | 2026-12-14 00:46 | [`84151996b`](https://github.com/jazzenchen/agent-hud-open/tree/v0.7.9) | [44 次提交](https://github.com/jazzenchen/agent-hud-open/compare/v0.7.8...v0.7.9) |
| [0.7.10](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.10) | 2026-12-15 03:01 | [`b13f2c664`](https://github.com/jazzenchen/agent-hud-open/tree/v0.7.10) | [71 次提交](https://github.com/jazzenchen/agent-hud-open/compare/v0.7.9...v0.7.10) |

[整个区间的比较](https://github.com/jazzenchen/agent-hud-open/compare/v0.7.5...v0.7.10) 有 251 次提交。总比较的文件列表达到 300 条，本次按相邻版本分别查看。五版均有 Windows x64 安装资产。[平台说明](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/docs/platforms.md) 的 Windows 核对基线更早，不能替代各版 Windows 说明或本机验收。复用上游实现前核对 [Apache-2.0 许可](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/LICENSE) 和所涉素材许可。

## 一、把悬浮 HUD、工作台、远程网页分开看

**首期 H0 的两项补充**　[实例筛选和额度直达](presence.md) 比上游默认规则更严格，允许零个 Agent 图标。[审批、问题及完成通知](hud.md) 要落实到原请求的写回和同一轮的后续进度。下表中的 H1 指第二阶段的诊断和扩展。

上游 [产品说明](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/README.md) 分开演示屏幕边缘 HUD 和浏览器工作台。用户截图含本机网页地址、项目树、对话、右栏时间线，按 Web Remote 的工作台布局对齐。本地对应 `WorkspaceWindow`。桌面常驻条和弹出面板对应 `RailView`、`DrawerView`。手机/浏览器远程页另计，不能将远程页全部能力算到桌面 HUD。

**最值得补的是状态和动作之间的联系。** 看到某条消息后，用户应能判断当前由哪一端处理、卡在哪里、下一步可做什么，并直接回到对应任务。重复增加额度环或再建一个会话列表，对这条路径帮助有限。

下表本地路径以 `apps/desktop/src/` 为起点。`T/` 指 `apps/desktop/src-tauri/src/`，`C/` 指 `crates/hud-core/src/`。每个链接指向上游 v0.7.10 的具体实现，按任务编号交给主计划中的负责人。

| 看得见的差别 | 本地已有与缺口 | 建议取舍 |
| --- | --- | --- |
| [按边拖动并保留外形][drag]、[停靠轮廓和光晕][glow] | `types.ts` 有 simple/notch 和四边，`windows/RailStrip.tsx` 有多种刻度、悬停、发光、切边。未见等价的悬浮外形与隐藏残留形态独立配置 | H2 独立定义外形和隐藏样式。拖到侧边后仍可恢复上一次样式。旧设置不丢 |
| [图标悬停速览][peek]、[可进入单个会话统计][sessions]、[套餐价值][value] | `components/panel/HoverPanel.tsx` 已有额度、历史、消息和请求，`SessionsSection.tsx` 可打开统计。先核查传入的会话 ID，避免点一行后只落在总表 | H1 优先点到原会话。M1 的额度折算明确采样周期和本机范围 |
| [未送达消息专栏][held] 展示[原因和下一步][heldrow] | `components/InspectorComposer.tsx` 有发送记录、撤回、按 workspaceTask 跳转，`T/mcp/journal.rs` 有回执和幂等。未见跨会话统一的持有端、重试条件和可取消等待 | H1 + M0 把已有记录聚合成可操作列表。单条发送状态应与工作台一致 |
| [实际持有进程][holder]、[释放后接管][take]、交还 | `T/mcp/clients/codex.rs` 已探测占用，`thread/queue/add` 已接入，`CodexOwner` 是部分路由能力。尚缺从徽标到解释、等待、接管、交还的统一路径 | H1 先显示已证实的归属。M0 再开放动作。Windows 不关外部窗口，不强夺 |
| [问题选项独立预览][options]、[会话归档批量确认卡][acard]、重启后的有效请求 | `components/InteractionCards.tsx` 已有问题和计划，`ApprovalCard.tsx` 有期限，`T/workspace/store/chats.rs` 有托管审批字段。落库不能证明原协议仍在等待 | H0 重连后先校验令牌和可响应性。A1 归档是单独的批量决策 |
| [新回复与无正文结束提醒][complete] | `windows/DrawerView.tsx` 有通知和返回动作，`components/AgentToolsPanel.tsx` 有工作台入口。`InspectorComposer.tsx` 可传任务，长列表冷启动可能滚走 | F2 + H0 给待审、异常、完成分别传明确目标。交付链接属于本地扩展 |
| [会话归档、恢复及外部同步][archive] | `T/workspace/board.rs` 的 ArchiveMember 处理项目群成员。`store/sidebar.rs` 会排除已归档的 bot。二者都不能代表完整可恢复的会话档案 | A1 先上 HUD 本地归档和检索，再做经证实的客户端同步。不可把项目删除当归档 |
| [设置总览][overview]、[逐来源读取节奏][pace]、[Windows 背景][backdrop] | `windows/settings/settingsNav.ts` 已有 Agents 和 Display，`ClientQuotaPane.tsx` 已有客户端额度，`T/standalone_windows.rs` 有实验性 Acrylic。未见等效总览和通用的每来源定时器 | H2 复用现有页面，增加诊断入口与节奏设置，玻璃失败时保留实色和可读对比 |
| [定制面板的布局计算][placing]、[展开过渡][origin] | `components/HudDesign.tsx`、`T/hud_design/` 和 `windows/useHudRegions.ts` 已实现定制及命中区域。功能存在不等于动画、尺寸和可点击区域都正确 | H2 用固定宽度控件、快速开合、100%/150% 双屏做回归。不要重写设计器 |

## 二、逐版取舍与移植注意点

### [0.7.6](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.6)　先让人知道消息去了哪里

- **优先 M0、H1**。沿用本地 [Codex 路由](../../apps/desktop/src-tauri/src/mcp/clients/codex.rs)，参考上游 [队列][queue] 和 [Windows 占用探测][holder]。外部已占用时说明进入哪一端的队列、暂停后可能需要 Resume。无法确认时保留原请求号。外部拥有的轮次不能冒充本地可停止。不要把 `exec` 当作超时后重发的通用兜底。
- **随后 H2**。按实际读取源合并定时任务，允许手动或 15 秒到 1 小时、可选抖动。刷新动效只等待本次选中的来源。统一透明与字色，验证设置、统计、标注窗口标题栏以及 HUD/统计的 Acrylic。1080×776 是上游统计窗口的尺寸，与工作台默认尺寸无关。macOS Liquid Glass 不列为 Windows 任务。

### [0.7.7](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.7)　消息可纠错，后台减少无效工作

- **优先 M0**。参考 [replaces][replace] 和 [重连接收][rejoin]。批量替换限定同一发送者、同一目标、最多 20 条，逐项反馈。插件重新在线后，只对确认从未投递且原因单一的消息在 24 小时内补投一次。已接收、结果未知和手动撤回都不可重放。DeepSeek 自身排队撤回须有插件明确确认。
- **优先 P1、H2**。把项目枚举与会话列表解耦。支持 Codex 多根目录时只传项目实际授权根。上游将 Windows 项目列表超时从 5 秒放宽到 20 秒，关键是慢请求不能堵住列表。借鉴增量统计和搜索，做本地测量。上游的耗时数字不充当本地实测。
- **Windows 稳定性**。参考 [Windows HUD][whud] 和 [进程查询][process]，测试拔屏后恢复置顶、面板可点击、托盘可退出。WorkBuddy 用 Git Bash 的启动链单列兼容性核查。不可见页面停止取数的发布描述涉及 Mac，本地按 WebView 可见性和宿主最小化信号另做。

### [0.7.8](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.8)　最值得参考的 HUD 交互版本

- **H1、H2**。引入 Floating 的命名，区分自动隐藏后保留停靠轮廓或细条，拖离刘海仍能保留样式。设置先呈现待处理和运行健康，再进入 Agent、HUD、面板。统一桌面通用外观时保留工作台三主题的显式覆盖。处理开合时点击落错控件、托盘长时间运行后失效。
- **H0、H1、M0**。恢复仍然有效的审批，展开选项预览，展示子会话归属和占用提示。Claude CLI 可用性、插件、许可不足按原因显示。仅在用户点击后提供外部处理入口。远程端的接管与交还按钮本版存在失效记录，流程以 0.7.9 修复后为参考。
- **R1**。项目标题新建、会话内文件与 Markdown 预览、子会话问题、模型与思考等级均可借鉴。上游扩大已配对客户端能读取的范围，本地保持现有授权范围，不能只为功能对齐而扩大默认共享。

### [0.7.9](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.9)　会话可追溯、可恢复

- **A1、M0**。区分“仅在 HUD 归档”和“同步到原客户端”。处理等待、失败、搜索、恢复、父子范围、重新活跃。客户端若会连带清理工作树或旁支必须明确预览，先不开放有破坏性副作用的同步。Claude CLI 在本版本没有原生归档，明确仅本地。展示当前持有者，消息来源不会改变归属。
- **投递约束**。Claude 插件 Steer 以 2.1.333+ 为上游门槛，仍要探测实际能力。正在结束的轮次、已停止的轮次和不支持的版本需给出不同结果。此处的 Steer 是引导本轮，区别于切换引擎创建新会话。
- **R1**。借鉴按需加载旧日志、归并子会话、安静项目折叠及 HTML 文件的隔离预览。先只读源码和静态内容。上游能显示脚本不构成本地放开脚本的理由。

### [0.7.10](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.10)　投递可靠性、计价和平台细节

- **立刻 F0，随后 M0**。参考 [历史保护][journal]，损坏原件留存、读失败禁止空覆盖。Codex 每次使用前校验当前路径，原客户端暂停要告知等待 Resume。Claude 已接收但一分钟未开始的情形进入待核实，不能凭超时重发。日志缺失只影响该会话。工作树显示可归并到仓库，执行仍绑定精确 cwd。
- **Windows 特例**。上游人发消息可自动接管，Windows 只接无人持有的会话，不会关闭别的程序。Agent 消息和 Steer 都不触发接管。用户等待接管的消息最长一小时，可撤回且跨重启。建议本地先显式接管，稳定后才提供可关闭的自动选项。该一小时规则不能与 0.7.7 插件重连的一天窗口混用。
- **M1**。本地 [pricing.rs](../../crates/hud-core/src/ledger/pricing.rs) 已有原币字段和统一美元估算，[StagePanels](../../apps/desktop/src/windows/workspace/StagePanels.tsx) 仅接收 costUsd。参考上游 [成本计算][cost]、[币种展示][money]，按真实端点和价格版本保留原币，人民币、美元各自汇总。不要把原折算结果再计一次。额度总价值显示周期、已用比例和估算范围。
- **H2、R1**。浮窗预布局，固定宽度控件取自然高度。远程页显示附件、改进审批空间、刷新持有状态、等待消息切换为 Steer 时先确认取回旧消息。更改模型或权限的请求不走此快捷操作。
- **C1**。上游新增 Alma 只读数据、OpenCode 2.1.0 起的消息能力、Windows ZCode/Qoder/WorkBuddy 的状态与回合末接收，及 DeepSeek 衍生桌面端插件目录修复。本地 [stop_delivery.rs](../../crates/hud-platform-win/src/stop_delivery.rs) 已覆盖部分路由，不能重复报作全新客户端。先查识别、安装、加载、投递、回执各层。Qoder CN/QoderWork 仅有相同钩子不代表实机通过。

## 三、哪些不照搬

1. 上游 Windows 说明仍不提供 Claude Code 通用 Stop。保留本地受管会话已有的可验证停止动作，外部会话另做能力判断。两种停止不可混为一谈。
2. 上游各客户端归档、接管、原生 Steer 能力并不一致。禁止将图标、安装探测、当前持有者、实际可写性合并成一个布尔值。
3. 保留本地 [remote/api.rs](../../apps/desktop/src-tauri/src/workspace/remote/api.rs) 的桌面审批限制。手机订阅、跨设备账号体系、苹果平台玻璃、Linux 桌面环境均不纳入这轮。按用户要求，**不启动、不联调、不运行 Antigravity 相关测试**。
4. “任务交付中心、统一验收竞速、智能交接预览”是本地产品提案。上游的文件预览、队列和持有者模型可以借鉴，不能当作这些新模块的现成交付证明。

[drag]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/scene/useHUDDrag.ts#L133
[glow]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/scene/DockGlow.tsx
[peek]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/scene/AgentPeek.tsx
[sessions]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/panel/SessionsSection.tsx#L47
[value]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/panel/PlanValueSection.tsx
[held]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/held/HeldPanel.tsx
[heldrow]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/held/HeldRow.tsx
[holder]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/platform/src/os/windows/holder.rs
[take]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/messaging/src/held/takeover.rs
[options]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/permissions/QuestionOptions.tsx#L38
[acard]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/permissions/PermissionArchiveCard.tsx
[complete]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/alerts/CompletionAlertView.tsx
[archive]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/core/src/archive/mod.rs
[overview]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/app/src/settings/OverviewPane.tsx
[pace]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/app/src/settings/agents/AgentQuotaPace.tsx
[backdrop]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/host/src/hud/windows/backdrop.rs
[placing]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/panel/custom/placing.ts
[origin]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/scene/expanded-origin.ts
[whud]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/host/src/hud/windows.rs
[process]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/platform/src/os/windows/process.rs
[queue]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/platform/src/delivery/codex/queue.rs
[rejoin]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/messaging/src/held/rejoin.rs
[replace]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/messaging/src/replaces.rs
[journal]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/messaging/src/journal_file.rs
[cost]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/core/src/pricing/cost.rs
[money]: https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/ui/src/format/money.ts
