# Agent HUD Windows v0.7.5 移植任务书

> **v0.1.2 交接**　优先阅读[执行清单与待验收项](upgrade-0.7.10/next.md)。

> **2026-12-17 续篇**　从 v0.7.6 到 v0.7.10 的 [逐版差异](upgrade-0.7.10/upstream.md) 和 [Windows 分阶段任务书](upgrade-0.7.10/README.md) 已单独整理。下文保留 v0.7.5 基线。

**实施仓库**　`E:/agentgongztai/Agent HUD`  
**上游仓库**　`E:/agentgongztai/agenthub`，以正式标签 `v0.7.5`（`16e5253`）为准，对照 `v0.7.4`（`689920e`）。  
**交付目标**　先解决 Windows 上程序识别、工具连接和消息启动问题，再完善智能体设置、投递方式和界面。每项交付要有实现、验证和可复现的结果。  

[上游正式发布说明](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.5) · [两个标签的完整差异](https://github.com/jazzenchen/agent-hud-open/compare/v0.7.4...v0.7.5) · [本地实施总计划](windows-agent-hud-implementation-plan.zh-CN.md) · [本地客户端能力清单](windows-hud-client-capabilities.zh-CN.md)

## 2026 年 12 月 9 日 Windows 工作台交付

| 功能 | 已交付 | 验收与剩余事项 |
| --- | --- | --- |
| P1 群聊派活 | 指挥官、子任务、并发限制、暂停派活、待处理收件箱、Git 工作树 | 三个隔离会话的派活回归通过，覆盖结果回到同一父会话、离线重试、失败确认和重启恢复 |
| P3 托管会话 | Codex App Server 和 Claude Code 双引擎，支持流式回复、原生会话续接、审批、停止和群聊派活 | 本机两种原生 CLI 的协议握手通过。隔离 WebView2 和协议样本验收了会话恢复、审批、停止、幂等和跨引擎任务回传 |
| P4 生图与生视频 | Gemini 生成设置、群聊生成专员、用户确认、每日上限、产物预览和首帧引用 | 隔离样本验证了草稿、确认、上限、失败状态、重启、预览和同项目引用。真实 Gemini 生图与视频生成待使用有效 API 密钥验收 |
| 移除项目 | 标题栏确认、运行中操作拦截、事务清理和切换到剩余项目 | 隔离验证通过。源目录、Git 工作树、原始会话和生成文件各自在原路径使用 |

前端生产构建及三语 1127 键检查通过，Windows Release 构建使用 `cargo build --offline --release -p agent-hud -p hud-hook`。交付时核对了主程序、Hook 和 WebView2 加载器的 SHA-256，确认原桌面 **Agent HUD** 快捷方式与新 `bin/agent-hud.exe` 的启动和 MCP 工具注册。回滚备份为 `bin/backup-20261209-165021-006`，含旧版文件和工作台数据库。部署后清理了 2.3 GiB 的 Cargo 构建产物。

[工作台用法](agent-tools.md#项目工作台) · [托管会话实现](../apps/desktop/src-tauri/src/workspace/managed.rs) · [多模态实现](../apps/desktop/src-tauri/src/workspace/media.rs) · [项目移除实现](../apps/desktop/src-tauri/src/workspace/store/projects.rs)

## 0. 2026 年 12 月 8 日续作与便携版交付

### 本机便携版交付

- Antigravity 额度页可选择 CLI 状态行、本地语言服务器或 CLI `/usage`。三个客户端共用额度来源，消息设置独立。过期状态行隐藏百分比。
- API 中转配置可命名、分组、关联或取消关联登录账户，并保存显示顺序。现有配置保留按 HTTPS 源识别的稳定标识，组内余额按原账户及币种显示。
- 显示设置按屏幕保存灵动岛气泡是否合并。拆开后，沿两个气泡分别上报可点击区域。旧设置默认延续现有合并布局。
- 前端生产构建、三语 1007 键校验、Clippy 和 Windows Release 构建通过。工作区 Rust 测试 398 项通过、0 项失败，默认忽略 4 项。
- Release 隔离运行验证了 MCP 握手、工具注册和预先保存的 Codex 路径。部署后核对主程序、Hook 和 WebView2 加载器的哈希与验收产物一致。新版已从原 `bin` 启动，MCP 已发现 11 个工具。桌面 `Agent HUD` 快捷方式继续指向该入口。
- 旧版备份在 `bin/backup-20261208-142334-543`。通过 `cargo clean` 移除 18,302 个文件并释放约 10.9 GiB，复核 `target` 已清理。
- 环境未提供可用的 WebView2 自动化调试入口，真实窗口点按和跨屏效果仍待人工复核。生产签名更新、受支持版本的 Antigravity ACP 和独立的局域网页面继续各自验收。

### 本轮实现

| 工作包 | 源码交付 | 下一步 |
| --- | --- | --- |
| A/B/C | 自定义程序在启动和修改时生效，Claude 启动使用发现器返回的实际程序。Codex 按最深唯一项目根归属，目录在项目外时只传工作目录。修正隔离或无 MCP 配置时 app-server 的传输配置 | 用当前 Windows 客户端核对设置、实际启动、项目归属与队列消费。保留明确的入队与已消费区分 |
| D/E | Claude 插件签到只更新为已启动进程。匹配到同一会话的初始消息记录后更新原回执。固定路线统一用于 HUD、MCP、跟进及会话可达性 | 实机验证 Claude 信任批准、拒绝、晚到确认，以及同一目的会话的投递行为 |
| F/G | 每个智能体新增独立「额度与账户」页，沿用已有额度刷新和账户数据。HUD 已接入按具体回合停止 DeepSeek，同时显示中断回执 | 完成独立额度引擎选择和 API 配置命名、归并、拆分。实测 DeepSeek 请求卡、权限与 Kimi |
| H/I | ACP 使用操作系统锁释放隔离目录，已有性能基准与复测记录 | 用受支持的 `agy` 版本测 ACP 握手、队列与清理再接桌面投递。继续实测完整的桌面轮询 |
| J | 实际 Dock 已读取独立透明度，设置窗和 Dock 响应同一偏好。Acrylic 显示全部成功、部分成功及失败 | 实机核对跨屏、缩放、透明区域和玻璃效果。继续气泡合并和 Claude Desktop 事件接入 |
| K/L | K 保持独立阶段。本机生产签名参数尚未配置 | 桌面链路验收后继续 K。生产发布需要更新源、验证公钥和私钥，随后实测签名升级与旧会话恢复 |

本机 Codex CLI `0.174.0-alpha.17` 在隔离目录实测通过 app-server 握手和只读项目查询。Claude Code 本机版本为 `2.1.337`。Antigravity CLI 本机版本为 `1.5.18`，低于 ACP 适配器要求的 `1.5.22`。

### 本轮验收记录

- 前端生产构建、平台边界、文件大小和三语 995 键检查通过。Vite 仍提示主构建块超过 500 kB。
- `cargo test --workspace --locked` 通过 398 项，默认忽略 4 项。`cargo clippy --workspace --all-targets --locked` 和 `cargo build --workspace --locked` 通过，现有 Clippy 警告需在发布验收时按影响核对。
- 新构建的 `target/debug/agent-hud.exe` 使用独立测试配置启动成功。MCP 完成握手，工具清单包含 `get_hud`、`list_sessions`、`send_message`、`start_session`，会话发现读取到了启动前保存的 Codex 路径。
- 当时待实测的条目包括登录账户下的 Claude 信任与发消息、DeepSeek 原生停止、Windows 窗口点按及签名升级。该轮隔离验收时的 `bin` 来自 12 月 6 日，后续交付见本页较新的记录。

[程序设置](../apps/desktop/src-tauri/src/commands/clients.rs) · [Codex 项目匹配](../apps/desktop/src-tauri/src/mcp/clients/codex_projects.rs) · [Claude 启动对账](../apps/desktop/src-tauri/src/mcp/clients/claude/start_receipts.rs) · [额度与账户页](../apps/desktop/src/windows/settings/agents/ClientQuotaPane.tsx) · [HUD 发送框](../apps/desktop/src/components/InspectorComposer.tsx)

### 续作前的复核记录

本轮比对 12 月 7 日的任务书、其他 agent 留在本地的交接记录和实际代码，并复跑构建与测试。Git 只有一个 `main` 工作树，HEAD 为 `fbaa65c`。本轮功能仍在工作区改动中。各 agent 的实时状态和具体归属未能独立核实，进度以代码入口和复跑结果为准。`bin/agent-hud.exe` 仍是 12 月 6 日的产物，验证本轮功能要使用当前源码构建的临时版本。

| 工作包 | 当前做到哪一步 | 剩余交付 |
| --- | --- | --- |
| A · 客户端发现 | 设置卡已异步探测，自定义路径、来源、版本和能力有迹可循，Codex／Claude 已接共用候选 | 补齐冷启动直接调用、修改路径后的最新值和安装诊断一致性 |
| B · MCP、Hook 和插件 | Codex TOML 移除和禁用识别已修，诊断与对应操作已接入实际详情。桌面 Rust 单测全部通过 | 在真实 Codex 新旧会话、Claude 插件和一个 Windows 钩子客户端验收配置、握手和恢复 |
| C · Codex Windows | 自装 CLI 优先级已改，持久队列可入队，Desktop 有深链唤醒 | 完成 Desktop 项目归属、授权的项目外目录，以及未加载线程的消费确认 |
| D · Claude 目录信任 | 隔离信任写入和并发回归已补。适配器可区分启动、等信任和开始 | 修正对外回执和自动回执更新，实测批准、拒绝和进程早退 |
| E · 智能体消息页 | 实际详情已显示投递方式、能力、MCP 诊断和证据。HUD 手动发送遵循固定路线 | 让 MCP 互发、跟进消息和会话发现遵循同一固定路线，复验每个客户端详情 |
| F · 额度页 | 可复用现有账户关联、额度读取与刷新 | 完成独立选择来源、API 配置命名、归并、拆分和持久顺序 |
| G · HUD 发送框 | 已可从 HUD 发往现有会话或提交新会话。已有 DeepSeek 模型校验、停止后端和 Kimi KAP 测试 | 接通真实停止控件及中断回执。核验 DeepSeek、Kimi 实际客户端，以及支持权限模式的入口 |
| H · Antigravity ACP | 已有程序探测、隔离启动、模拟协议、生命周期测试、验证矩阵和额度时效模型 | 本机 `agy` 为 `1.5.18`，低于适配器门槛 `1.5.22`。完成 Windows 实测后接桌面投递和设置 |
| I · 性能 | 已增加活跃文件保留与轮换、零漏读断言、回执缓存和清理计数。三项性能专项均通过 | 做真实日志与完整轮询验收，记录延迟、读取和回执更新 |
| J · HUD 和统计界面 | 原生标题栏、显示排序、审批卡命令、会话行入口和 Acrylic 实验开关已有实现 | 接实际 Dock 透明度，补按屏幕合并气泡与 Claude Desktop 事件，实测 Windows 点击和缩放 |
| K · Web Remote | 现有 LAN 状态上增加授权、文件、会话模块草稿，三个新模块尚未接进编译或监听入口 | 独立排期。接通监听和授权后，在 Windows 与同网第二台电脑的浏览器验收 |
| L · 集成与发布 | 前端生产构建和工作区默认 Rust 测试通过。待准备本轮签名产物 | 收口各工作包，验证旧数据迁移、签名安装升级和旧会话 MCP 恢复，再部署 |

### 需要修改的地方和验收条件

1. **A/C · 统一实际运行时的程序选择。** 目前在读取设置卡或调用 `list_sessions` 时才发布已保存路径。设置路径的命令先改配置，再独立探测，实际运行仍可能读到旧缓存。让执行入口读取当前配置或由启动与配置变更统一刷新。用不同的自装、Store 和自定义测试程序验证冷启动直接执行、改路径后立即执行，以及设置页、启动、投递和 MCP 诊断的一致性。Codex 项目内启动还需确认项目归属，授权的普通目录需保留原工作目录。未加载线程需要明确唤醒或等待，并用目标线程消费事件更新回执。 [设置与保存路径](../apps/desktop/src-tauri/src/commands/clients.rs) · [会话发现](../apps/desktop/src-tauri/src/mcp/listing.rs) · [Codex 执行与队列](../apps/desktop/src-tauri/src/mcp/clients/codex.rs)
2. **D · 把等待态贯穿回执和完成提醒。** 适配器已返回 `launched` 和 `awaiting_trust`，但 MCP 仍把这两种状态序列化为 `delivered: true`，启动历史也可能记为已到达。让未确认的启动保持待定。用户通过信任后，只有匹配到首条消息证据才能升级同一回执。对账目前只轮询 `queued`，需补等待中的启动。用同一请求 ID 验证批准、拒绝、早退、超时和晚到确认。 [Claude 适配器](../apps/desktop/src-tauri/src/mcp/clients/claude.rs) · [对外回执](../apps/desktop/src-tauri/src/mcp/journal.rs) · [到达状态](../apps/desktop/src-tauri/src/mcp/messages.rs) · [轮询对账](../apps/desktop/src-tauri/src/mcp/follow_up.rs)
3. **E · 让固定投递覆盖全部入口。** HUD 已读取每个客户端的固定路线，MCP 的 `agent_send` 及其排队分支、自动跟进仍走自动选择，`list_sessions` 也没有按固定路线计算可达性。统一从后端做路线决策，覆盖 HUD、MCP、跟进、可达性与能力显示。同一目的会话在所有入口给出一致结果。固定不可达时说明原因，结果未明时保持原请求及回执。分别覆盖 Codex Desktop／CLI、Kimi Desktop／CLI、重启持久化和不可用路线。 [固定路线入口](../apps/desktop/src-tauri/src/mcp/chain.rs) · [MCP 互发](../apps/desktop/src-tauri/src/mcp/messages.rs) · [偏好与迁移](../apps/desktop/src-tauri/src/mcp/preferences.rs)
4. **G · 完成用户可点击、可确认的原生操作。** 当前 `hud_stop` 没有接到实际 Tauri 命令或 HUD 控件。先把已验证的 DeepSeek 停止接到对应回合，补前端的「已中断」状态和对关联待答卡的处理。已有权限模式字段，目前支持列表为空。只在走通实际客户端协议后显示该选项，缺少实机证据时保持实验标识。验收须从 HUD 点击操作并比对真实回合、回执和待答卡。 [发送框](../apps/desktop/src/components/InspectorComposer.tsx) · [停止与权限](../apps/desktop/src-tauri/src/mcp/chain.rs) · [前端回执类型](../apps/desktop/src/agentToolsApi.ts)
5. **F/H · 区分额度来源和 Antigravity 消息能力。** F 先做独立额度页及旧 API 配置迁移，保留现有账户、余额和排序。H 的 ACP 已进入核心库测试，桌面投递仍返回关闭，额度时效模型也需要接真实读数。准备受支持版本的 Windows `agy`，先实测隔离会话的握手、启动、队列和退出清理，再接能力、设置和路由。当前隔离锁靠创建文件，异常退出会留下锁。补进程退出后自动释放或安全恢复，验证两个实例互斥、强制退出后可重启。保留旧版原因，权限、停止、插入指令按实测矩阵逐项开放。 [账户额度入口](../apps/desktop/src/components/AccountQuotaSection.tsx) · [ACP 版本与能力](../crates/hud-core/src/agents/antigravity/acp/route.rs) · [隔离会话锁](../crates/hud-core/src/agents/antigravity/acp/own.rs) · [额度时效](../crates/hud-core/src/agents/antigravity/quota_source.rs)
6. **I · 核对完整轮询和晚到确认。** 文件超限与旧的活跃日志漏读已有返修。使用同一负载比较快查、批量追齐和安静轮询。完整桌面轮询还要记录回执文件及 Claude 提示文件的打开数，并覆盖同长度替换、删除重建、到期、D 的晚到确认。用实际 Windows 日志补一次时间线。 [混合负载断言](../crates/hud-core/src/watchers/perf_load/tests.rs) · [回执与清理计数](../apps/desktop/src-tauri/src/mcp/follow_up.rs)
7. **J · 把预览和实验状态对齐实际窗口。** Dock 独立透明度已进设置和预览，运行中的 Dock 仍读取通用透明度。把两处接同一偏好，验收实时调整、重启和旧配置迁移。Acrylic 后端有成功计数，命令目前未将该结果交还前端，需处理零成功和部分成功。Claude Desktop 事件解析器尚未接消费入口，先取脱敏客户端样本再验证卡片。补跨屏气泡与透明区域命中。 [预览透明度](../apps/desktop/src/windows/settings/display/SmallHUDPreview.tsx) · [实际 Dock](../apps/desktop/src/windows/RailStrip.tsx) · [原生窗口](../apps/desktop/src-tauri/src/standalone_windows.rs) · [Claude Desktop 事件](../apps/desktop/src/components/statistics/claudeDesktopEvents.ts)
8. **K/L · 分开验收远程与桌面交付。** K 先将草稿接进现有 LAN 模块、TLS 监听和撤销流程，跑授权、分页、拒绝未授权路径与重连，再接已经验证的桌面操作，用两台同网电脑复验。L 用隔离构建验证旧配置、升级后的会话连接、签名产物和篡改拒绝。发布前给出安装版与便携版的验证记录。 [LAN 模块](../crates/hud-core/src/lan/mod.rs) · [LAN 设置](../apps/desktop/src/windows/settings/RemoteLanPanes.tsx) · [签名发布脚本](../scripts/build-release.ps1)

### 本轮独立复跑

- `npm --prefix apps/desktop run check` 通过，包含生产构建、类型检查、平台边界、文件大小和三语 990 键校验。Vite 报告主构建块超过 500 kB。
- `cargo test --workspace --locked` 通过，394 项通过、0 项失败，包含桌面 119 项与核心库 226 项。默认忽略 4 项，包括三项性能专项和一项实机 Antigravity 探测。核心库还有 3 条 Antigravity 未使用函数警告。
- 指定 Windows 桌面测试目标复跑 `cargo test -p agent-hud --bin agent-hud --locked card_build_is_cold_slow_and_warm_cheap -- --nocapture` 通过。53 张卡片构建冷测 3.95 秒，第一次热测 103 毫秒。当前日志的 `warm2` 打印了卡片数，需要改为实际耗时后再记录第二次热测。
- `cargo test -p hud-core --locked perf_ -- --ignored --nocapture` 通过 3 项。574 文件的混合负载中，旧排序三轮均为 0/30，新排序三轮均为 30/30，最迟 3 个快查轮次，末批 1.02–1.21 秒追齐。逐条发现的中位数约 2.7–3.0 秒，最慢约 10.6 秒。批量写入 1 次扫描追齐，安静轮询的文件检查中位数 3 毫秒。
- `git diff --check` 通过。Windows 已安装客户端的实际收发、界面操作和签名升级仍待验收。

## 1. 分工和集成顺序

| 工作包 | 优先级 | 交付 | 依赖 |
| --- | --- | --- | --- |
| A | P0 | 统一 Windows 客户端发现和能力判定 | 首先确定共用字段及接口 |
| B | P0 | MCP、Hook 和插件状态，升级断线诊断与修复 | 复用 A 的发现结果，在临时构建上验收真实连接 |
| C | P0 | Codex 路径优先级、Desktop 项目归属、未加载线程的队列唤醒 | A 的程序选择和本地消息回执 |
| D | P0 | Claude Code Windows 项目信任与隔离目录启动 | 可独立做信任判断和测试，接 A 的发现结果 |
| E | P1，固定路线一致性为发布门槛 | 每个智能体的消息页与投递方式选择 | A、B，接入 C、D 的真实状态 |
| F | P1 | 每个智能体的额度页、读数来源、API 配置归并 | A 的客户端 ID，与 E 共用页面导航 |
| G | P1 | HUD 发送框、新开会话、权限模式、DeepSeek 和 Kimi | A、E 的能力接口，C、D 的启动入口 |
| H | P1 | Antigravity ACP Windows 验证和分阶段集成 | A、E、G；发现与协议测试可以提前做 |
| I | P1 | 扫描与消息回执性能 | 可与 A 至 H 并行 |
| J | P2 | HUD、统计、审批卡和 Windows 外观 | 可并行开发，合入前与 E、G 联调 |
| K | 独立阶段 | Web Remote 与 Windows 局域网浏览器访问 | 桌面投递、权限和审批链路通过之后 |
| L | 发布验收 | Windows 安装、签名更新、旧版迁移和交接 | 各工作包随改随验，最终由集成 agent 统一验证 |

下一轮优先实测 **A/C 的程序与队列、B 的新旧会话连接、D/E 的启动回执与固定路线、G 的原生操作**。F 补额度引擎和 API 配置管理，J 补跨屏及 Claude Desktop 事件，I 独立复核桌面完整轮询。H 在拿到受支持的 Windows 客户端后验证。K 作为独立阶段，L 按本页发布门槛验收桌面交付。

本地 `main` 的提交基线是 `fbaa65c`，当前工作区还含上一轮未提交的功能和素材。开始时用 `git status --short` 检查分配给自己的工作区，确认分支基线包含本地已完成的消息、额度、签名更新和 Windows 点按修复。新 worktree 如果只基于该提交，需由集成者先提供包含这些改动的基线，再进行集成验证。上游本地仓库包含两个发布提交，标签引用尚未同步。可直接运行 `git diff 689920e..16e5253` 或 `git show 16e5253:<文件路径>`。

## 2. P0 工作包

### A · 统一客户端发现和能力判定

**要做什么**　让智能体设置、启动会话、消息投递、MCP 安装与诊断读取同一发现结果。第一批覆盖 Codex、Claude、Antigravity、Kimi，并给其他客户端提供兼容入口。

**怎么做**

1. 在现有客户端目录、发现器和卡片数据上扩展。记录稳定客户端 ID、Desktop／CLI／IDE 类型、候选路径、选中路径、版本、发现来源、检测过的位置和不能使用的原因。对版本或登录未知的情况保留未知状态。
2. 支持用户指定绝对路径。默认结合 PATH、常见安装目录、桌面捆绑程序、应用商店注册和扩展发现。Codex 自装 CLI 优先于捆绑副本。Antigravity 的 `agy` 与 IDE 启动器分别探测。AppX 升级和旧 PATH 要可以重新发现。
3. 把安装状态、客户端版本、会话是否可达以及操作是否受支持分别交给后端判定。前端和 MCP 工具消费同一结果。复用本地 `AgentKind`、`client_surface` 和历史账本 ID。

**验收标准**

- 同一测试客户端在设置、发送框和 `list_sessions` 中使用一致的程序与能力结论。已安装但未连接的会话有清楚区别。
- 覆盖自定义路径、旧 PATH、只有 Store 版、只有桌面版、同时装多个副本、路径失效与安装后刷新。候选列表或原因足以定位问题。
- Windows 脱敏样本覆盖带空格和中文的路径。Codex CLI 与 Desktop、Kimi Code CLI 与 Desktop 分别验证；Kimi 消费者桌面端按自己的客户端身份处理。

本地参考　[Windows 发现](../crates/hud-core/src/clients/facts_windows.rs) · [客户端卡片](../crates/hud-core/src/clients/cards.rs) · [消息路由](../apps/desktop/src-tauri/src/mcp/clients/mod.rs)  
上游参考　[客户端发现](https://github.com/jazzenchen/agent-hud-open/tree/v0.7.5/src/crates/platform/src/installs) · [客户端能力声明](https://github.com/jazzenchen/agent-hud-open/tree/v0.7.5/src/crates/agents/src/brand)

### B · MCP、Hook 和插件状态与恢复

**要做什么**　在各智能体页面显示配置实际状态和当前会话的连接情况，给出对应的安装、更新、启用、修复或重开会话动作。

**怎么做**　区分未安装、已配置待连接、已连接、用户禁用、用户移除、路径失效、版本待升级与更新后旧会话未重连。诊断结合配置项、助手版本和会话握手或进程证据。沿用已有 OpenCode 禁用保护，修正 Codex 配置移除和断线诊断。修复仅修改必要字段，保留用户的显式关闭值、手写字段和其他服务器。Claude Code 显示插件版本和操作状态。根据适配器实际支持，完善 Cursor、TRAE、WorkBuddy、ZCode、Qoder、Pi、OpenCode 的配置入口，沿用本地安装许可。

**验收标准**　用临时配置覆盖 Codex TOML、OpenCode JSON、至少一个其他 JSON 客户端和 Claude 插件。修复两次结果一致，重启后手动关闭和移除仍有效，自定义字段保留。旧 Codex 会话在升级后失联时显示可执行的恢复说明，新会话重连后更新状态。配置成功但尚无会话握手时显示「已配置」，MCP 工具与双向消息能力分别核对。

本地参考　[客户端 MCP 安装](../apps/desktop/src-tauri/src/mcp/client_setup.rs) · [Agent 工具入口](../apps/desktop/src-tauri/src/agent_tools.rs) · [Claude 插件](../apps/desktop/src-tauri/src/mcp/clients/claude.rs)  
上游参考　[组件状态卡](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.5/src/packages/app/src/settings/brands/BrandFittings.tsx) · [显式禁用与 Codex 断线](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.5/src/crates/platform/src/hud_tools/turned_off.rs)

### C · Codex Windows 项目归属与队列唤醒

**要做什么**　识别实际使用的 Codex 程序，正确启动项目内外的会话，让已被 Codex 接受的队列在支持的场景进入处理。

**怎么做**　沿用本地持久队列、请求 ID 和目录白名单。启动前读取实际项目归属，归到唯一可确定的 Desktop 项目；白名单内的普通文件夹用工作目录启动。遇到等深度归属冲突时解释原因。分开处理活跃线程、Desktop 未加载线程、CLI 线程和离线线程。只有确认当前通道接收失败、且未提交消息时，才尝试另一条允许的路线。需要后台服务的场景提供明确入口和状态。

**验收标准**　真实 Windows 环境验证项目内目录、已授权但不属于任何 Desktop 项目的目录、独立任务目录和拒绝未授权目录。覆盖目录联接和同目录别名。验证忙碌后消费队列、未加载线程唤醒、应用关闭后的回执、相同请求 ID 重试、超时结果不明与当前版本不可插入指令时的表现。队列被接受和目标会话开始处理有各自证据。

本地参考　[Codex 投递与启动](../apps/desktop/src-tauri/src/mcp/clients/codex.rs) · [Windows Store 发现](../apps/desktop/src-tauri/src/mcp/clients/codex_store.rs) · [启动目录规则](../apps/desktop/src-tauri/src/mcp/chain.rs)  
上游参考　[Windows 项目归属修复](https://github.com/jazzenchen/agent-hud-open/commit/1a31f80c) · [未加载线程队列](https://github.com/jazzenchen/agent-hud-open/commit/e848c748)

### D · Claude Code Windows 项目信任

**要做什么**　解决 HUD 启动 Claude 会话时已信任目录被误认，以及隔离任务目录无法启动或原因不明的问题。

**怎么做**　按 Claude 自己的配置位置和路径写法判断信任，Windows 规范路径转换成正斜杠键，并识别受信任祖先。普通项目用 Claude 自己的确认流程，HUD 创建的隔离任务目录按项目已有权限约定单独处理。只有确实需要写入时才更新 HUD 自己的任务目录条目，保留原配置和其他项目。

**验收标准**　在临时配置分别验证默认与自定义配置目录、盘符、空格与中文、信任祖先、普通项目未信任、隔离目录、损坏配置和重复操作。用 Windows Claude Code 完成一次实际启动与首条消息确认，未信任项目提示可读，原有信任记录保留。

本地参考　[Claude Code 启动](../apps/desktop/src-tauri/src/mcp/clients/claude.rs)  
上游参考　[Claude 的 Windows 信任键](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.5/src/crates/platform/src/delivery/starts/trust.rs)

## 3. P1 工作包

### E · 每个智能体的消息页和投递方式

**要做什么**　让所有现有智能体能打开详情，并在同一位置查看启用、实时状态、提醒、在 HUD 上回答、自动批准、消息和 HUD 工具。消息页展示当前支持、需配置、可由其他方式完成或暂不支持的操作。

**怎么做**　沿用现有智能体详情和偏好。接入 A、B 输出，显示发送、接收、新开、停止、插入指令等能力与原因。对有多个已验证方式的客户端提供自动选择和固定选择。固定方式只触达它可处理的会话。排队与插入指令按用户偏好执行，显式关闭的全局和单客户端设置继续有效。

**验收标准**　已安装、未安装、只读额度、仅能启动、单通道及多通道客户端均有详情。逐项核对启用、实时状态、提醒、HUD 回答、自动批准、消息及工具。已支持的操作可保存并生效，暂不支持的操作显示实际原因。固定方式重启保留，桌面与 CLI 各有独立设置。对于同一目的会话，界面、MCP、Tauri 和自动跟进使用同一路线，不可达时回执说明原因。

本地参考　[智能体详情](../apps/desktop/src/windows/settings/agents/ClientDetail.tsx) · [客户端服务控件](../apps/desktop/src/windows/settings/agents/ClientServices.tsx)  
上游参考　[智能体设置](https://github.com/jazzenchen/agent-hud-open/tree/v0.7.5/src/packages/app/src/settings/agents) · [固定投递方式](https://github.com/jazzenchen/agent-hud-open/commit/43de5d25)

### F · 额度来源和 API 配置管理

**要做什么**　提供独立额度页，支持按来源选择或刷新，管理多个账户、API 配置和合并视图。

**怎么做**　沿用现有额度读取、账户归并与私有配置存储。额度的来源选择与消息设置独立。给 API 配置稳定 ID、可编辑名称、提供商及币种，可归入同一权益下的账户视图并拆开。保留隐藏账户、额度窗口和顺序。区分实时读取、缓存、登录过期和读取失败。显示与哪个客户端或 API 用量有关，避免将同一账户余额重复计入总额。沿用已有凭据读取入口。

**验收标准**　同一账户跨 CLI／Desktop 正确关联，独立组织和不同币种各自显示。两条 API 配置重命名、合并、拆分、重启后归属和顺序可追溯。更换额度来源不影响消息设置。刷新失败给出原因，测试输出、快照和截图不出现真实凭据。

本地参考　[账户额度界面](../apps/desktop/src/components/AccountQuotaSection.tsx) · [额度刷新](../crates/hud-core/src/watchers/quotas.rs) · [手动 API 配置](../apps/desktop/src-tauri/src/account_actions.rs)  
上游参考　[额度独立选择](https://github.com/jazzenchen/agent-hud-open/commit/88d757bc) · [API 配置命名和归并](https://github.com/jazzenchen/agent-hud-open/commit/a115ab76)

### G · HUD 发送框、权限模式、DeepSeek 和 Kimi

**要做什么**　从 HUD 选择会话发送或新开会话，并在已验证客户端上提供其原生权限模式和操作。

**怎么做**　把当前发送框与后端启动、目录白名单和回执链路连通。支持 Codex、Claude Code、DeepSeek Harness、Kimi Code 的对应已验证入口。权限模式默认选择客户端自己的默认值，有运行中切换能力时通过客户协议处理。停止只作用于指定且可控制的回合；有确认后更新会话状态和该回合的待答卡。DeepSeek 在创建前校验模型与推理档位，保留客户端默认设置。Kimi Code Desktop 优先验证已有 KAP；CLI 和 Desktop 的身份、能力和可用性分别记录。

**验收标准**

- 从 HUD 选授权目录，启动一个会话并确认首条消息，重复请求不创建第二个会话。提交不确定时有收据可查。存在等待审批时给出相应反馈。
- DeepSeek Harness 实测停止后记录「已中断」、待答卡清理、指定模型和推理档位不改全局默认；选择器缺失时无第二个空会话。
- Kimi Code Desktop 在真实 Windows 客户端验证新开、空闲接收、忙时排队、重复请求和回执。服务关闭时有提示。暂缺实机时保留实验标识并提交模拟协议结果、待测客户端版本与步骤。
- 权限模式和停止只在实际通道支持时出现。没有验证的 Codex 或 Claude Windows 停止路线保持其真实状态。

本地参考　[HUD 发送框](../apps/desktop/src/components/InspectorComposer.tsx) · [消息与启动后端](../apps/desktop/src-tauri/src/mcp/messages.rs) · [DeepSeek 插件](../apps/desktop/src-tauri/src/mcp/clients/addons/script/deepseek.mjs) · [Kimi KAP](../apps/desktop/src-tauri/src/mcp/clients/kimi.rs)  
上游及厂商参考　[DeepSeek 选择器修复](https://github.com/jazzenchen/agent-hud-open/commit/339d00e7) · [原生权限模式](https://github.com/jazzenchen/agent-hud-open/commit/782f7576) · [Kimi 官方集成文档](https://www.kimi.com/code/docs/en/kimi-code-cli/guides/other-agents.html)

### H · Antigravity ACP Windows 验证与接入

**要做什么**　确认 Windows 上可用的 `agy` 入口，逐步接通 HUD 自己启动的 ACP 会话，同时标明额度数据来源和时效。

**怎么做**　先用模拟进程验证握手、队列、超时与清理，然后使用已授权的 Windows 安装与测试账户验证。将 ACP helper 的数据隔离，维持客户端支持的连接、队列和权限卡，记录被它实际管理的会话。对旧版本、未登录、未启动和运行中等待批准分别提供原因。已有 Desktop、IDE 和语言服务器方式使用各自偏好与能力，未知结果只做查询。额度标明状态行、`/usage` 或语言服务器来源，旧状态行读数显示过时。

**验收标准**　提交 Windows 安装来源、版本和验证矩阵。至少验证握手、启动、忙时队列、退出清理和显式失败；权限卡、停止、插入指令需分别实测后才标可用。验证 ACP 不接管现有 Desktop 会话，旧版本或无可用程序时保持现有已验证功能。新增 helper 若进入发行包，L 负责核对签名更新包也带上它。

本地参考　[客户端发现与角色](../crates/hud-core/src/clients/catalog_explicit.rs) · [Antigravity 额度](../crates/hud-core/src/agents/antigravity/quotas.rs)  
上游参考　[ACP helper](https://github.com/jazzenchen/agent-hud-open/tree/v0.7.5/src/apps/acp) · [通道适配](https://github.com/jazzenchen/agent-hud-open/tree/v0.7.5/src/crates/platform/src/delivery/acp)

### I · 扫描和回执性能

**要做什么**　避免文件事件洪峰拖慢活跃会话，减少后台轮询无变化的消息回执。

**怎么做**　先用可重复的负载复现和计时。复用现有文件游标、读取范围与检查点，让活跃 Codex 文件的快速检查不被 Antigravity 批量重写淹没。对回执按文件身份与修改状态增量读取，删除、重建和写入失败后正确失效。记录冷启动、状态延迟、轮询打开文件次数和测试环境。

**验收标准**　混合负载中，持续更新的 Codex 会话仍能在快速检查周期附近刷新；批量扫描最终追齐。无变化时减少回执读取，修改后下一轮可见。重启、删除重建、队列撤回及晚到确认回归通过。提交相同负载下的改动前后结果。

本地参考　[扫描与检查点](../crates/hud-core/src/watchers.rs) · [文件观察器](../crates/hud-core/src/fs_watch.rs) · [消息队列对账](../apps/desktop/src-tauri/src/mcp/follow_up.rs)  
上游参考　[活跃会话快速扫描](https://github.com/jazzenchen/agent-hud-open/commit/61701569) · [回执文件增量读取](https://github.com/jazzenchen/agent-hud-open/commit/16e52532)

## 4. 体验和独立阶段

### J · HUD、统计窗和审批卡

**要做什么**　统计窗标题栏跟随主题，提供 Dock 独立透明度、额度窗和面板块排序、按屏幕合并灵动岛气泡。审批卡直接显示结构化输入里的命令，并可从对应会话行打开。调查 Claude Desktop 无 `wrap_up` 的后续选项卡，以及带图输入的文字展示。Windows Acrylic 放在实验页。

**怎么做**　复用现有主题、屏幕配置、统计列表、拖动和审批组件。已有的布局顺序和透明度通过默认值平滑升级。分别从会话行、HUD 和客户端事件验证请求定位与解决。先做原生标题栏、排序和卡片，再做 Acrylic。对 Claude Desktop 以脱敏样本确认事件格式后接入。

**验收标准**　明暗主题切换、拖拽与键盘调整、保存重启、跨屏配置和 125%／150% 缩放均正常。至少有一项真实 Windows 鼠标命中验证，包含透明区域让点击穿透。Acrylic 开关关闭与开启后分别验证窄窗、焦点、辅助功能树和 HUD 点击，故障保留在实验状态。Claude 样本覆盖带图文字和后续选项卡，重复事件只出现一次。

本地参考　[统计窗口](../apps/desktop/src-tauri/src/standalone_windows.rs) · [显示与顺序](../apps/desktop/src/windows/settings/display/PanelSection.tsx) · [请求卡](../apps/desktop/src/components/InteractionCards.tsx)  
上游参考　[Windows DWM 标题栏](https://github.com/jazzenchen/agent-hud-open/commit/6cf2ec6d) · [HUD 与实验玻璃](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.5#hud-statistics-and-experimental-glass)

### K · Web Remote 与 Windows 局域网浏览器访问

**要做什么**　让同一局域网内的另一台电脑通过浏览器连接 Windows HUD，查看分页会话、时间线和获准访问的文件与媒体，并使用已验证的远程操作。

**怎么做**　先盘点本地 LAN 设置和协议。从桌面已验证的操作抽取共用服务，浏览器发起的发送、开始、停止和回答与后台扫描各自调度。按浏览器连接的授权提供会话分页、时间线和文件预览。处理连接重建与授权撤销，Windows 公用网络或防火墙阻断时给出诊断提示。托盘工作台提供已验证的浏览器访问入口。

**验收标准**　真实 Windows 主机与同一局域网内另一台电脑的浏览器完成授权、刷新、分页、断线重连、主机重启恢复和授权撤销。后台扫描或慢停止时其他操作仍有响应。失效授权与未授权文件路径的请求被拒绝。记录主机和浏览器版本，桌面版仍可单独验收。

本地参考　[远程与 LAN 设置](../apps/desktop/src/windows/settings/RemoteLanPanes.tsx) · [LAN 模块](../crates/hud-core/src/lan/mod.rs)  
上游参考　[v0.7.5 发布说明中的 Web Remote 更新](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.5)

macOS Spaces、Liquid Glass、Apple Silicon 专用哈希加速和 Linux 打包归跨平台阶段。当前 Windows 交付继续沿用本地完成钩子、检查器、撤回、回复领取和已验证的点击修复。

## 5. L · 集成与发布验收

1. **构建与测试。** 在仓库根目录执行 `npm --prefix apps/desktop run check`、`cargo test --workspace --locked` 和 `cargo clippy --workspace --all-targets --locked`。每个工作包补覆盖关键回归的测试。记录工具链、命令、通过结果和仍存在的相关警告。
2. **兼容与端到端。** 用旧配置、现有账本和消息回执升级。验证保留客户端 ID、已登录账户、用户开关、历史、幂等请求 ID、撤回、`get_replies` 和纸飞机选项。选 Codex Desktop、Claude Code CLI、一个 Windows 完成钩子客户端、一个仅额度客户端，走设置页、正常功能入口和重启。
3. **安装与更新。** 便携版和 NSIS 安装版分别启动。检查 Hook、WebView2 和获准新增的 helper 随包交付。使用本地签名打包流程生成安装包、`.sig`、`latest.json`。验证原包可通过验签、篡改包被拒绝、升级后旧会话的 MCP 状态可解释。生产发布依赖配置发布密钥和 HTTPS 源。
4. **本地部署。** 先在隔离目录启动验证。若分工包含部署，备份原 `bin`，退出旧版，替换产物，核对桌面快捷方式与启动结果，再按发布安排清理临时构建产物。源码工作包只交付给集成者，由集成者统一合并和执行部署。

[本地发布脚本](../scripts/build-release.ps1) · [签名打包工作流](../.github/workflows/signed-update.yml) · [本地更新实现](../apps/desktop/src-tauri/src/updates.rs) · [Tauri 官方更新文档](https://v2.tauri.app/plugin/updater/)

### 每个 agent 的交接格式

| 项目 | 回报内容 |
| --- | --- |
| 工作包 | 编号、分支或提交、实际交付范围 |
| 代码入口 | 用户如何使用、后端或 MCP 从哪里调用、关键文件 |
| 验证证据 | 测试命令和结果、实际 Windows 客户端版本、可复现步骤；界面改动附脱敏截图或录屏 |
| 功能状态 | 分别写明已通过自动化、已通过真实 Windows 客户端、已通过模拟、待实测或当前不支持 |
| 集成说明 | 配置迁移、并发或失败处理、依赖的工作包，以及复验或回退方法 |
