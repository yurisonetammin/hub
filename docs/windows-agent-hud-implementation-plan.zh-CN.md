# Agent HUD Windows 版实施计划与开发交接

**日期**　2026 年 12 月 3 日  
**实施仓库**　`E:\agentgongztai\Agent HUD`，审查基线 `a622b93`  
**参考仓库**　`E:\agentgongztai\agenthub`，审查基线 `2be0262a`  
**目标**　让现有和新增智能体都有统一的客户端设置页。自动识别 Windows 上的客户端，尽可能复用已登录账户，按实际支持的能力提供额度、会话、状态和交互。所有新客户端都配产品图标和原创机器人。先保证 Windows 安装版可用，再推进局域网与跨平台能力。

截图作为功能和信息层级参考。它展示了 Codex Desktop 的启用开关、实时状态、完成提醒、在 HUD 上回答、自动批准、消息、HUD 工具和账户归并。界面沿用本地项目的组件与视觉风格。开发和验收使用脱敏账户示例。

Windows 桌面工作台已另行交付群聊派活、P3 托管会话、P4 生图与生视频，以及移除项目。工作台阶段编号独立于本文第 5 节的发布优先级。复验时先看 12 月 9 日交付记录，再按用户手册操作。 [工作台用法](agent-tools.md#项目工作台) · [发布与验收记录](windows-v0.7.5-port-task-book.zh-CN.md)

## 1. 每个客户端的设置页

所有已有客户端、新增客户端和仅提供额度的服务都能从「设置 → 智能体」打开详情页。厂商可以分组，同一厂商的 Desktop、CLI、IDE 等客户端各有可直接打开的详情。Codex Desktop 与 Codex CLI 用来打通第一条完整链路，全量接入使用同一份页面模板。

| 页面内容 | 应实现的行为 |
| --- | --- |
| 页头 | 返回智能体列表，显示产品图标、完整客户端名、安装或发现状态，以及刷新入口。刷新显示进行中、成功或失败。合并重复刷新，同一厂商已有在途读取时复用该任务。 |
| 启用 | 单客户端持久化。关闭后停止该客户端的实时展示、新通知和新的 HUD 交互。已等待的请求按该客户端的协议交还。重启保留设置，历史仍可检索。共用账户有其他已启用的读取方时继续读取。 |
| 实时状态 | 显示已验证的运行、等待输入、等待批准、结束等状态。只有安装、进程或窗口信号时显示「已安装」「已打开」或「未知」。上次已知状态过时后有明确反馈。 |
| 完成提醒 | 按客户端控制。根据实际完成事件或已验证的会话变化提醒，每次完成只发一次。依赖实时状态的客户端在实时状态关闭时解释依赖，并保留用户偏好。 |
| 在 HUD 上回答 | 支持哪类请求就显示哪类能力，例如工具批准、问题、计划。有效设置与客户端、传输、Hook 信任及版本状态关联。HUD 和原客户端竞态回答时只接受第一个有效结果。 |
| 自动批准 | 默认关闭。只应用于当前已有审核策略明确允许的工具请求，保留现有高风险检查、只允许一次等行为。问题、计划与能力未验证的客户端保持人工处理。 |
| 消息 | 显示关闭、可用、只收、仅轮末可收、需安装组件或当前受限等实际状态。受支持的客户端提供操作入口。全局许可、客户端许可、会话身份与线程状态同时生效。 |
| HUD 工具（MCP） | 显示可安装、已安装、关闭、需在客户端启用或当前不支持。适用时提供安装、修复、移除、复制配置，或指向厂商说明。工具权限、消息通道和客户端 Hook 分别展示。 |
| 账户 | 显示厂商、脱敏账户标签、套餐、读取来源、新鲜度、额度或余额。像 Codex CLI 与 Desktop 使用同一账户时显示「已合并」和来源，两页可以引用同一条额度。不同工作区、地区或独立权益按实际账户身份区分。需要网页备用登录时，把按钮和原因放在账户区。 |
| 近 30 天调用 | 显示归属于当前客户端的调用和用量，并可打开统计明细。有会话但缺 Token 字段时照常显示会话，用量记为未提供。旧记录的来源未知时归入「来源未知」，保留在厂商统计。仅额度服务可以查看账户额度，调用区说明数据来源。 |

功能区对所有客户端可见，包括仅支持快捷入口的客户端。每一行用真实状态表达「已关闭」「需配置」「读取失败」「此版本不支持」或「待验证」。只给已接通的功能提供可操作开关。后端统一判定能力与有效设置，前端按结果渲染。通过同一入口修改偏好，收到成功后显示新值，失败时反馈原因。

**验收页面**　至少走通 Codex Desktop/Codex CLI 共用账户、一个支持 Hook 的第三方 CLI、一个仅额度服务、一个只支持启动的桌面端、一个未安装客户端。验证键盘、窄窗、深浅色、中英日文案、关闭重启，以及改一个客户端不串改同厂商的另一个。

[本地智能体详情](<E:/agentgongztai/Agent HUD/apps/desktop/src/windows/settings/agents/AgentDetailPane.tsx>) · [上游详情](E:/agentgongztai/agenthub/src/packages/app/src/settings/agents/AgentDetail.tsx) · [上游功能判定](E:/agentgongztai/agenthub/src/packages/app/src/settings/agents/features.ts) · [上游账户卡](E:/agentgongztai/agenthub/src/packages/app/src/settings/agents/AgentAccounts.tsx)

## 2. 客户端身份、账户与本机发现

1. **保留账本身份。** 现有 `AgentKind` 继续承担兼容标识。沿用 `client_surface` 区分同一厂商的不同客户端。新增独立产品才分配新 ID。保留旧配置、旧账本、历史筛选与既有 API 的读取行为。覆盖首次升级、重复启动与卸载前后的历史读取。同一会话被两个来源发现时按稳定身份去重。
2. **先识别安装，再读取账户。** Windows 发现使用已知签名应用、安装注册、应用包、快捷方式、可执行文件、配置根与会话目录。区分「已安装」「有会话」「已读取账户」。没有历史会话的客户端也能出现在已检测到的列表。WSL 继续按来源身份独立归因。
3. **优先复用已有登录。** 优先使用客户端已经登录的受支持接口、账户缓存或官方用量记录。域名、账户身份和额度归属由对应适配器确认。凭据留在原客户端或允许的本机凭据存储。诊断只写脱敏来源和错误类型。API Key 接入、消费端订阅、模型供应商套餐分别记录。
4. **区分失败原因。** 前端至少能表达待读取、无套餐、登录过期、凭据暂不可读、接口失败和有过期缓存。登录按钮跟随原因。Cursor 扫描多份数据库时，一个失败的候选后还有其他候选可读。Claude Code 补上游的客户端用量接口路线，Desktop 继续按独立账户来源采集。Codex 沿用 `app-server` 与会话额度兜底，补更多账户的设置入口。
5. **用样本验收归并。** 同一 Codex 登录在 Desktop 与 CLI 显示一个账户和一次额度，两个客户端各自的近 30 天用量仍可筛选。Windows 空数据目录能检测已安装客户端。重新登录、退出、临时网络失败、历史记录不带来源、旧 Cursor 数据库挡在前面等情况都有对应验证。

[本地账本结构](<E:/agentgongztai/Agent HUD/crates/hud-core/src/ledger/store.rs:107>) · [上游 Windows 发现](E:/agentgongztai/agenthub/src/crates/platform/src/discovery.rs:59) · [本地账户轮询](<E:/agentgongztai/Agent HUD/crates/hud-core/src/watchers/quotas.rs>) · [Cursor 当前候选逻辑](<E:/agentgongztai/Agent HUD/crates/hud-core/src/agents/cursor/account.rs:304>) · [上游账户来源说明](E:/agentgongztai/agenthub/docs/accounts.md)

## 3. 已有客户端拆分与新增接入

### 现有客户端拆分和账户解释

| 对象 | 做到什么程度 | 参考 |
| --- | --- | --- |
| Codex Desktop / Codex CLI | 两个详情、独立开关、共享账户归并、按客户端统计。保留 Desktop IPC 和 CLI Hook 的各自来源。 | [上游拆分](E:/agentgongztai/agenthub/src/crates/agents/src/split.rs) · [本地 Codex 账户](<E:/agentgongztai/Agent HUD/crates/hud-core/src/agents/codex/account.rs>) |
| Claude Desktop / Claude Code CLI | 沿用本地已识别的来源。补 Windows Desktop 安装证据、独立详情和过滤。用脱敏样本验证 Desktop/Cowork 会话专用索引，再验收精确返回与交互。共享配额按账户去重。 | [本地入口来源](<E:/agentgongztai/Agent HUD/crates/hud-core/src/agents/claude/transcript.rs:123>) · [上游 Desktop 索引](E:/agentgongztai/agenthub/src/crates/agents/src/claude/desktop_index.rs) |
| Antigravity Desktop / IDE / CLI | 三个客户端详情，沿用已有三套会话来源。Windows 独立验收 CLI 状态栏回调。产品基线沿用上游对旧消息、审批、新建会话和调试端口的关闭策略。公开 ACP 或 Hooks 单独验证。 | [本地来源分类](<E:/agentgongztai/Agent HUD/crates/hud-core/src/agents/antigravity/transcript.rs:9>) · [上游限制](E:/agentgongztai/agenthub/src/crates/agents/src/access.rs:81) · [Google 公开接口说明](https://antigravity.google/docs/faq?authuser=1) |
| Kimi Code CLI / Kimi Code Desktop | 本地 `kimi` 主要读 Kimi Code 会话和额度，并有 Moonshot API 余额来源。拆分两个 Code 客户端，根据会话来源归因。Windows 安装识别和 ACP 单独验收，遵守上游 wake/start 的能力开关。 | [本地 Kimi](<E:/agentgongztai/Agent HUD/crates/hud-core/src/agents/eco/kimi.rs:20>) · [上游拆分](E:/agentgongztai/agenthub/src/crates/agents/src/split.rs:69) · [上游 ACP](E:/agentgongztai/agenthub/src/crates/agents/src/kimi/acp.rs:26) |
| MiniMax / MiniMax Code | 将 MiniMax 标为套餐额度来源，以 API Key 读取。将 MiniMax Code 标为独立客户端登录态来源。本地两者已有账户读取，会话扫描尚未实现。历史与工作状态需要真实输入样本。 | [本地扫描与账户](<E:/agentgongztai/Agent HUD/crates/hud-core/src/agents/eco/minimax.rs:296>) · [上游账户说明](E:/agentgongztai/agenthub/docs/accounts.md) |
| GLM / ZCode | GLM 标为 Coding Plan 套餐来源，ZCode 保持独立客户端及会话记录。在同一权益得到确认时显示共享来源，避免两行额度被加总。 | [本地 GLM](<E:/agentgongztai/Agent HUD/crates/hud-core/src/agents/eco/glm_ark.rs:303>) · [本地 ZCode](<E:/agentgongztai/Agent HUD/crates/hud-core/src/agents/eco/zcode.rs>) · [ZCode 套餐文档](https://zcode.z.ai/cn/docs/configuration) |

### 新产品首版交付

每个产品交付独立识别、详情页和原创 Bot。下表的能力按 Windows 可取得的公开接口或脱敏样本逐项验收。使用自有测试账户或合成数据。真实会话数据留在测试环境，交接只传脱敏结果。

| 对象 | 实施与边界 |
| --- | --- |
| **Kimi 桌面版 / Kimi Work** | 用户优先项。与两种 Kimi Code 客户端独立。做识别、打开和产品卡，优先验证 Work 模式插件或本地事件可否读到开始、结束与任务 ID。Chat 的同步历史、Work 的本地历史及官方额度分别验证。 [官方下载](https://www.kimi.com/en/products/download) · [插件说明](https://www.kimi.com/help/plugins-and-skills/overview) |
| **千问办公** | 使用独立 `qwen_work`，接替主列表里的办公入口。保留 `qoder_work` 旧配置、历史、Hooks 与协议身份，可折叠显示「旧版」。两者账户和积分独立。国内企业版 HTTP Hook 与国际站公开的本地命令 Hook 分别验收。先验证 Windows 个人版的开始、结束事件，再决定能否发布实时状态。 [官方迁移公告](https://www.alibabacloud.com/zh/notice/product_change_feature_discontinuation_announcement_for_qoderwork_86e?_p_lc=1) · [Windows](https://docs.qwenwork.cn/install/windows) · [国内企业 Hook](https://docs.qwenwork.cn/desktop/hooks) · [本地命令 Hook](https://docs.qwenwork.ai/zh/desktop/hooks) |
| **Command Code** | 识别 Windows `cmdc` 或 `command-code`。实现 JSONL、Token、状态 Hook 和按 ID 返回会话。分支和回退用样本做去重。 [会话](https://commandcode.ai/docs/sessions) · [Hook](https://commandcode.ai/docs/hooks) · [CLI](https://commandcode.ai/docs/reference/cli) |
| **Prime Agent CLI** | Windows x64 发现、会话与已运行会话的 `attach`。验证后台会话状态与 transcript 数据。A2A 管理的会话独立处理。 [官方仓库](https://github.com/PrimeIntellect-ai/prime-agent) |
| **Muse Code CLI** | Windows 发现、日志、Hook 和工作状态。官方 ACP/SDK 可在单独阶段验证可控会话，Windows 没有 Muse 内置跨会话消息。 [官方文档](https://dev.meta.ai/docs/muse-code) · [ACP](https://meta-models.github.io/muse-code-sdk/next/guides/editors-acp/) |
| **Manus Studio** | 发现并打开桌面端。用户授权 API Key 后读有权访问的任务和状态、在线设备。标明账户和读取范围。桌面离线历史、审批以及执行权限单独验证。 [桌面版](https://manus.im/desktop) · [任务](https://open.manus.im/docs/v2/task.list) · [设备](https://open.manus.ai/docs/v2/device.list) |
| **Step Code Desktop** | 发现并打开官方 Windows 应用。对照 CLI 的会话格式，用一份桌面、一份 CLI 样本确认能否共用读取器与怎样归因。 [官方桌面下载](https://platform.stepfun.com/step-code) · [官方 CLI 源码](https://github.com/stepfun-ai/Step-Code) |
| **Perplexity** | 先交付 Windows 识别与打开。开发者 API 单独归账，消费端历史、状态和订阅额度等待公开接口或可验证的数据。 [Windows 应用](https://www.perplexity.ai/en-GB/hub/products/computer-for-windows) · [开发者 API](https://docs.perplexity.ai/docs/getting-started/overview) |
| **Gemini Desktop** | 作为独立消费端交付识别与打开。Gemini CLI、Antigravity、Google API 项目分别归因。桌面会话与工作事件待验证。 [桌面客户端](https://gemini.google/desktop/) · [API 用量](https://ai.google.dev/gemini-api/docs/billing) |
| **千问桌面版** | 以国内千问消费端为首版，做安装识别与启动。千问办公、千问桌面版、Qwen Code 各有独立入口。消费端数据接口待验证。 [国内 PC 下载](https://www.qianwen.com/download) |
| **豆包桌面版** | 先做识别与启动，普通豆包桌面的会话和实时事件待验证。「豆包工作」是另一个产品。 [电脑端](https://www.doubao.com/download/desktop) · [豆包工作公告](https://www.bytedance.com/newsroom/introducing-doubao-work?locale=zh) |

## 4. 应用图标和机器人

- **两套资源。** 应用图标用于列表、空闲态与设置。OMP 目前借用 Pi，改用 OMP 官网的现行图标。千问办公以对应国内正式 Windows 版本的图标为准，可从官方签名安装版核对实际图标，以官网标志辅助比对。记录来源、版本和可分发范围。用户最终看到官方产品图标与原创 Bot 两种形态。
- **每个新客户端都有可区分的原创 Bot。** 复用 Canvas 与现有状态动画。造型参考下表，先画可在小尺寸识别的轮廓，再补眼睛、工作动作、主题配色和静态帧。品牌家族的机器人共享部分风格，但 Desktop、CLI、IDE 的轮廓有明显差别。
- **显示条件。** 点击 HUD 图标、键盘激活、选中并展开时短暂或持续显示 Bot，具体沿用现有交互节奏。收到真实工作事件时显示相应动效。结束或超时回到空闲状态。只有发现证据的客户端支持手动展示 Bot，工作状态保持未知。保留关掉 Bot 或减少动态效果时的视觉反馈。
- **验收。** 刘海和简约模式各试一遍，含侧边栏、窄栏、深浅色和 Windows 缩放。当前横向栏和刘海有约 20 项、竖栏有约 10 项的显示上限，确保超出的客户端仍可从展开面板或设置找到。

| 客户端 | 可交给视觉 agent 的设计方向 |
| --- | --- |
| OMP、千问办公 | OMP 用终端机轮廓、双天线和光标。千问办公用折角文件夹与进度灯。 |
| Claude Desktop、Claude Code CLI | 桌面窗框和终端提示符。 |
| Antigravity Desktop、IDE、CLI | 悬浮舱、双栏面板和命令光标。 |
| Kimi Work、Kimi Code Desktop、Kimi Code CLI | 月形文件托盘、月形代码窗、月牙光标。 |
| Manus Studio、Perplexity、Step Code Desktop | 多层工作台、罗盘、三阶轮廓。 |
| Gemini Desktop、千问桌面版、豆包桌面版 | 双星、对话框、圆豆形助手。 |
| Command Code、Prime Agent CLI、Muse Code CLI | 终端插入符、同心环、音符触角。 |

[图标映射](<E:/agentgongztai/Agent HUD/apps/desktop/src/components/agentIcons.ts>) · [Bot 定义](<E:/agentgongztai/Agent HUD/apps/desktop/src/bots/bot-spec-extra.ts>) · [状态和渲染](<E:/agentgongztai/Agent HUD/apps/desktop/src/components/usage-meter/AgentUsageMark.tsx:117>) · [OMP 官网图标](https://omp.sh/favicon.svg) · [千问办公官网下载](https://qwenwork.cn/download)

## 5. 前三轮审查中的 Windows 发布与功能差距

| 优先级 | 工作 | 完成条件与参考 |
| --- | --- | --- |
| P0 | **NSIS 与 Hook 辅助程序** | 把 `agent-hud-hook.exe` 纳入安装包，并统一安装位置和运行时查找路径。固定打包 CLI 和依赖。验证 Windows 干净安装与升级、WebView2 前置依赖、实际客户端回调、移除由 HUD 管理的配置及用户原有设置保留。升级文件被占用时有明确反馈和可复验处理。 [本地发布脚本](<E:/agentgongztai/Agent HUD/scripts/build-release.ps1:34>) · [本地打包配置](<E:/agentgongztai/Agent HUD/apps/desktop/src-tauri/tauri.conf.json:35>) · [上游安装钩子](E:/agentgongztai/agenthub/src/apps/desktop/src-tauri/windows/installer-hooks.nsh) |
| P1 | **发布验证和更新入口** | 先做 Windows CI、版本单一来源、构建产物、校验和及发布信息入口，移除写死的版本回退。更新页明确显示当前支持的动作。需要内置更新时再交付签名验证、更新通道、确认重启和失败恢复。 [本地更新设置](<E:/agentgongztai/Agent HUD/apps/desktop/src/windows/settings/ExperimentalUpdatesPanes.tsx:166>) · [上游 Windows CI](E:/agentgongztai/agenthub/.github/workflows/windows.yml) · [官方更新方式](https://agenthud.app/docs/zh/getting-started/install/) |
| P1 | **审批等待策略** | 官网默认 10 分钟，可选 1、3、5、10、30、60 分钟。本地 Hook 默认 60 秒且有更短上限。同步处理设置、后端、命令行参数与各回调超时。在客户端有上限时显示实际有效时长。到期交还客户端，幂等处理迟到回应。 [本地 Hook](<E:/agentgongztai/Agent HUD/crates/hud-hook/src/main.rs:70>) · [请求说明](https://agenthud.app/docs/zh/hud/requests/) |
| P1 | **真正的局域网配对** | 从上游 LAN 分享协议和 Windows 凭据存储适配起步，保留 WSL 回环桥的独立用途。完成一次性配对、固定校验证书、按设备授权与撤销、只读快照和增量。至少用第二台设备验收配对、重启恢复、撤销和断线。手机厂商或版本限制如实显示。 [本地 LAN 页面](<E:/agentgongztai/Agent HUD/apps/desktop/src/windows/settings/RemoteLanPanes.tsx:151>) · [上游 LAN 协议](E:/agentgongztai/agenthub/docs/local-network.md) · [官方 iPhone 说明](https://agenthud.app/docs/zh/phone/iphone/) |
| P2 | **HUD 自定义与统计** | 保留现有草稿、用户保存和丢弃。补选择器及自定义控件点击后的统计、设置、复制动作。补子 agent 时间轴，逐轮 Token 和子会话归因不重复。用 100%、125%、150% 的 Windows 文本与显示比例检查点击命中和拖拽。 [本地 HUD 控件](<E:/agentgongztai/Agent HUD/apps/desktop/src-tauri/src/hud_design/catalog.rs>) · [官方 MCP](https://agenthud.app/docs/zh/mcp/) · [上游时间轴](E:/agentgongztai/agenthub/src/packages/app/src/sessions/TurnPanel.tsx:159) · [上游坐标转换](E:/agentgongztai/agenthub/src/packages/app/src/lib/hud-units.ts) |
| 后续 | **浏览器工作台、更多语言、跨平台与移动端** | 工作台是可单独交付的项目，涉及会话浏览、文件与可批准动作。现有 Inspector 可继续使用。Windows 先支持同网手机查看。macOS/Linux 构建、额外语言、iCloud Remote、Watch、实时活动分别立项；产品发行、账号权益和 Apple 能力有各自的验收前提。 [上游平台矩阵](E:/agentgongztai/agenthub/docs/platforms.md) · [上游工作台说明](E:/agentgongztai/agenthub/README.zh-CN.md) · [官方 Remote](https://agenthud.app/docs/zh/phone/remote/) |

## 6. 给开发 agent 的任务单

总负责人先确认基础配置、共享类型、客户端 ID 和验收数据形状，指定一个人合并协议与类型。各工作包可在隔离分支并行，优先提交小批变更，再由负责人串起一次完整 Windows 测试。产品级开关最终由后端能力判定，页面、HUD 和 MCP 复用同一份结果。

| 工作包 | 怎么做 | 交付到什么程度 |
| --- | --- | --- |
| A Windows 发布 | 修 NSIS 资源，检查运行时路径和 WebView2 前置。将安装打包与现有检查接入 CI，记录构建和版本。参考第 5 节。 | 在干净 Windows 环境从安装包启动，至少一个 CLI 的 Hook 从安装、触发、回应到移除都有记录。 |
| B 客户端发现与账户 | 实现独立发现，整理身份、错误与账户来源，修 Cursor 多候选，补 Claude 读取和 Codex 多账户。参考第 2 节。 | 提供已安装未使用、已登录、授权过期、临时失败、多个候选及同账户共享的样本和结果。 |
| C 通用设置与首批拆分 | 先用 Codex Desktop/CLI 跑通截图页。接入 Claude 与 Antigravity 的拆分，再接所有注册客户端。参考第 1 节。 | 每个注册客户端都能打开详情。重启后开关保持，功能有实际效果，错误有提示，账户去重和近 30 天筛选正确。 |
| D Kimi 与千问办公 | 优先做 Kimi Work Windows 验证，再接两种 Kimi Code 客户端。新增千问办公，用独立身份接入已验证的事件和配置。 | 返回各版本发现依据、工作事件样本和未验证能力列表。QoderWork 历史仍可查看，千问办公账户独立。 |
| E CLI 和 Manus | Command Code、Prime Agent、Muse Code 逐个接入，另外实现 Manus 授权任务读取。参考第 3 节各自资料。 | 每个产品有独立页面，发现、日志或官方 API 已通过至少一条实际读路径。状态、Token、跳转和交互逐项给出验收证据。 |
| F 其他桌面端 | Step Code Desktop、Perplexity、Gemini Desktop、千问桌面版、豆包桌面版先完成 Windows 识别和打开。 | 每款的详情和启动路径可验证。只有真实数据来源的项目开放用量与事件开关。 |
| G 图标与 HUD 机器人 | 先做 OMP 与千问办公，再为每款新增客户端实现原创 Bot。共用组件开启点击、活动和减少动态效果支持。参考第 4 节。 | 给出图标来源清单和 HUD 预览，包含点击、工作、侧栏窄位、深浅色和减少动态效果。 |
| H LAN、交互与统计 | 逐项推进配对、等待策略、布局控件与子 agent 时间轴。参考第 5 节。 | 交付各项端到端结果。远程权限按设备撤销，审批过期正确交还，控件只能触发明确支持的动作。 |

**建议合并顺序**　A 与 B 并行开始，C 先跑 Codex 样板。D 启动 Kimi Work 取样，H 的 LAN 可并行验证。C 的类型与控件合并后逐批接 D、E、F，G 与客户端适配并行出图。最后在安装版上统一验收页面、回调、机器人、账本和配对。

**每个 agent 回报同样的内容**　列出修改文件、实际使用的厂商资料或上游源码路径、已实现能力、未验证能力、迁移影响、运行过的命令，以及能够复现结果的脱敏样本或截图。区分 Windows 真机通过、自动化通过与只完成源码检查。已有会话和凭据的生产环境保持独立于测试。

### 可直接发给实施 agent 的任务说明

> 在实施仓库完成分配的工作包，先读本计划对应章节，再核对本地入口和指定的上游实现。以当前 Windows 项目为集成目标，沿用它的组件、账本和数据约定。遇到厂商能力不明确时，交付已经验证的部分，并给出缺失的样本或接口及验证方法。涉及共享类型或数据库修改时先和总负责人对齐。交付前按本计划的验收条件自测，回报变更、命令、证据和剩余事项。

## 7. 发布验收

1. **构建基线**　用 `npm --prefix apps/desktop run check` 和 `cargo test --workspace --locked`。前次审查中前端构建与 Rust 199 项测试均通过，新增改动以自己的测试报告为准。
2. **已有数据升级**　从旧配置和旧账本升级，检查用户偏好、来源未知的历史、QoderWork 历史、同账号共享配额、重新安装及重复启动。数据归因稳定。
3. **Windows 安装版**　验证安装与负责的 Hook 二进制、WebView2、真实客户端、本机登录复用和 Hook 信任。用回调、同应用原生回答、超时三个路径各完成一次请求。
4. **界面与动效**　逐类查看每种客户端详情、所有功能行以及禁用原因。验证点击 Bot、工作 Bot、结束恢复、显示器和缩放、布局草稿保存与撤销。验收截图使用虚构账户。
5. **连接与能力**　局域网若列入该次发布，在真实配对设备完成连接、增量、恢复与撤销。新增客户端按文档承诺的能力逐条验收。尚缺客户端版本、权限或真实样本的功能在设置页保持对应的待验证状态。

### Windows 签名更新

1. 在发布环境设置 `AGENT_HUD_UPDATE_URL` 和 `AGENT_HUD_UPDATE_PUBKEY`。更新源指向稳定的 HTTPS `latest.json` 地址，公钥填 Tauri signer 生成的公钥文件内容。把 `TAURI_SIGNING_PRIVATE_KEY` 和需要的 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 放进发布环境的 Secrets。相邻版本使用同一发布密钥。 [Tauri 更新插件](https://v2.tauri.app/plugin/updater/)
2. 同步提高工作区和 Tauri 的发布版本。手动运行 `Windows signed update` 工作流，或在装有 Rust、Node 和桌面依赖的 Windows 环境运行 `./scripts/build-release.ps1 -SignedUpdate -UpdateAssetBaseUrl "https://updates.example.com/releases/0.1.1/"`。
3. 将安装包和 `.sig` 放到该版本的 HTTPS 目录并验证可下载，再发布生成的 `latest.json`。工作流输出构建产物，部署更新源由发布者完成。签名构建不会覆盖本地便携版的 `bin`。
4. 用较旧的同公钥安装版检查更新，验证新版安装和启动。篡改安装包或使用错误签名会被拒绝。设置里可开启空闲时自动安装，使用原桌面快捷方式启动的便携版由本地构建流程更新。

### 本机便携版构建与清理

从仓库根目录执行以下命令，按顺序生成前端、Windows 主程序、Hook 和 WebView2 加载器。发行验证使用完整 [发布脚本](../scripts/build-release.ps1)。

```powershell
npm --prefix apps/desktop run check
cargo build --release --locked -p agent-hud -p hud-hook
.\scripts\ensure-webview2-dll.ps1 -Profile release
```

用独立数据目录验收 `target/release`。更新本机便携版时，备份现有 `bin` 中的程序和工作台数据库，退出旧桌面进程，复制三个构建产物到原 `bin`。从桌面 **Agent HUD** 快捷方式启动，核对程序哈希及 MCP 的 `tools/list`。

验收和部署结束后，可在项目根目录执行 `cargo clean`，并清理 `apps/desktop/dist` 与 `apps/desktop/node_modules` 下的 Vite 缓存。这些目录在下次构建时重建。便携版和回滚备份在 `bin`，用户工作台数据库和生成文件在 Agent HUD 数据目录。
