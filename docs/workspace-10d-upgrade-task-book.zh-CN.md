# Agent HUD 项目工作台 10 大维度升级实施计划书

> **v0.1.2 交接**　优先阅读[执行清单与待验收项](upgrade-0.7.10/next.md)。

> **2026-12-17 续篇**　后续开发优先执行 [HUD 与工作台升级任务书](upgrade-0.7.10/README.md)。首批包含 [只显示已打开的 Agent 和点击额度](upgrade-0.7.10/presence.md)、[边栏决定与完成提醒](upgrade-0.7.10/hud.md) 和 [当前版本验收表](upgrade-0.7.10/verification.md)。下文保留原有十个维度及历史记录。

**实施仓库**　`E:/agentgongztai/Agent HUD`  
**基线参考**　基于 2026-12-09 工作台交付基线（详见 [Windows v0.7.5 移植任务书](windows-v0.7.5-port-task-book.zh-CN.md) 与 [本地工具说明](agent-tools.md#项目工作台)）  
**文档定位**　面向独立执行 Agent 的工程级任务书。每个维度（D1–D10）均拆解至精确的数据库 Schema、协议契约、模块/文件拆分、内部复用入口、标杆源码参考、避坑清单与验收门禁，支持在独立 Git worktree 中并行开发与集成验收。

---

## 0.0 `feat/ws-10d-upgrade` 分支验收记录与波次推进状态（2026-12-11 Wave 4 终版验收完成）

**验收对象**　`E:/agentgongztai/Agent-HUD-ws10d`（分支 `feat/ws-10d-upgrade`，基线 `fbaa65c`，Wave 4 提交 `a8e2550`，已合入 `main`）。

### 1) 波次验收总览与最新门禁实测

| 波次 / 提交 | 范围与主要进展 | 门禁实测结果 | 验收判定 |
| :--- | :--- | :--- | :---: |
| 初版骨架审查（2026-12-09，未提交） | D1–D10 骨架与单测初版，存在 B1–B5 阻断 | `438 passed`，`47 clippy warnings` | **退回** |
| **Wave 1（`c9da681`）** | 清零 B1–B5（事件总线增量推送、Claude 常驻 `bound`/MCP、ConPTY UTF-8 截断、全表外键删除、删冗余/黑框） | `446 passed / 0 failed`、`0 clippy warnings`、`npm run check` PASS | **已通过** |
| **Wave 2（`251b462`）** | 落地 D2/D3/D4/D8 闭环初版，代码复核查出 ACP 二轮复放、审批风暴、`symlinkDirs`/`.cmd`、Codex/Claude 协议与成本 N 倍累加等 6 项 P0 缺陷 | `453 passed / 0 failed`、`0 clippy warnings` | **退回返修** |
| **Wave 2.5（`19b2c44`）** | 修复上述全部 6 项 P0 与主要 P1/P2 缺陷，并新增 12 个回归单测 | `npm run check` PASS（1266 i18n 键、≤333 行、platform 0 违规）；`cargo test --workspace --locked` **465 passed / 0 failed / 4 ignored**（`agent-hud` 183 / `hud-core` 230 / `hud-hook` 7 / `hud-l10n` 2 / `hud-platform-win` 43）；`clippy` **0 warnings**；`git diff --check` 0 | **已通过（留 2 处小遗留随 Wave 3 顺手收口）** |
| **Wave 3（`267e494`）** | 收口 Wave 2.5 2 项遗留；完整落地 D5（Workflow 持久化/门控、Fan-out 对比采纳清理、成员/角色治理）、D6（权限记忆全引擎接线、只读定时触发器、GitHub Issue/PR 面板）、D7（项目记忆注入/检索、全局+项目 Skills 开关与蒸馏）、D10（本地参考图/多参数/OpenAI-compatible/Range 视频流/导出通知编码成员） | `npm run check` PASS（1313 i18n 键、≤333 行、platform 0 违规、vite build 4.13s 无 chunk 告警）；`cargo test --workspace --locked` **474 passed / 0 failed / 4 ignored**（`agent-hud` 192 / `hud-core` 230 / `hud-hook` 7 / `hud-l10n` 2 / `hud-platform-win` 43）；`clippy` **0 warnings**；D5/D6/D7 临时 `allow(dead_code)` 全清；`git diff --check` 0 | **已通过（留 2 处微调随 Wave 4 顺手收口）** |
| **Wave 4（`a8e2550`）** | 收口 Wave 3 2 处微调（`triggers/scheduler.rs` savepoint 隔离、`github.rs`+`GitHubPanel.tsx` 可选引擎）；完整落地 D9（默认关闭 HTTPS+WSS 安全网关与多 Sink 事件流、编译期白名单移动 PWA + 零依赖 QR、SSH `remote_host` 持久化与只读 Git 巡检、X25519+HKDF+AES-256-GCM E2EE 中继信封与 HTTPS/WSS 传输层） | `npm run check` PASS（**1375** i18n 键、≤333 行、platform 0 违规、`vite build` 4.21s）；`cargo test --workspace --locked` **481 passed / 0 failed / 4 ignored**（`agent-hud` 199 / `hud-core` 230 / `hud-hook` 7 / `hud-l10n` 2 / `hud-platform-win` 43）；`clippy` **0 warnings**；`workspace/` 全目录 `allow(dead_code)` **0 残留**；`git diff --check` 0 | **已通过（D1–D10 全部闭环）** |

### 2) 历史阻断项归档（已全部清零）

- **Wave 1 已清零（`c9da681`）**：B1（全量 `WorkspaceEvent` 发射与增量订阅）、B2（`claude::Session.bound`、常驻 `Control::Turn` 携带 `task` 与 MCP 合并清理）、B3（ConPTY UTF-8 边界截断与删 worktree 关闭终端）、B4（`delete_project()` 全子表外键清理）、B5（移除 `managed/pool.rs` 与杂物 `a.txt`、统一 `creation_flags`、47 条 Clippy 清零）。
- **Wave 2 6 项 P0 已清零（`19b2c44`）**：`Driver::prompt()` 清除旧 `ended` 防二轮复放、`acp_session` 审批去重+无截断流式+MCP 注入、`git_setup` `mklink /J` 与 `.cmd`/`.bat`/`pnpm`/`npm`/`npx` 无黑框执行、`codex.rs` 空对象权限回退 `requested`+`turn/session` 范围、`claude.rs` 捕获 `type=="user"` 的 `tool_result`+`AskUserQuestion` 保留原 schema、`attachments.rs` PNG/JPEG/WebP 魔数+Codex 图片输入+7 天清理、`budget.rs` 按原生会话去重记账防 N 倍累加误停房间、`inspector.rs`+`WorkspaceWindow` 自动拉起与回跳。
- **Wave 3 已收口（`267e494`）**：Wave 2.5 两项小遗留全部闭环（`checkpoint.rs` 手动 `Command::Create` 补调用 `remember(store, &chat, seq, &commit)?`；`WorkspaceWindow.tsx` 冷启动 `pendingCapture` ref 缓冲待 `data.room` 就绪回放）；D5/D6/D7/D10 完整落地并清除对应模块全部临时 `#[allow(dead_code)]`。
- **Wave 4 已收口（`a8e2550`）**：Wave 3 两处微调全部闭环（`triggers/scheduler.rs` `tick()` 采用单规则 `savepoint` 异常隔离并写回归单测；`github.rs` + `GitHubPanel.tsx` 为 `StartIssue` 补全可选 `engine` 参数，默认回退 `codex`）；D9 完整落地并清零 `workspace/` 下全部剩余 `#[allow(dead_code)]`。

### 3) D1–D10 逐维度验收矩阵

| 维度 | 验收判定 | 已实装部分 | 当前缺口 / 遗留项（源码核验） |
| :--- | :---: | :--- | :--- |
| **D1 运行时** | **已通过（Wave 1）** | `events.rs`、`runtime.rs`、`resident.rs`、`process_job.rs`、`chat_queue`、全量增量事件流与多轮复用已闭环 | — |
| **D2 多引擎** | **已通过（Wave 2.5）** | `acp.rs`+`acp_session.rs` 接通 `hud_core` `Driver`（二轮防复放、无截断流式 `TurnPiece`、审批去重与问答透传、MCP token 注入）、真实 CLI 探测、`handoff` 取最新 40 条并持久化 `model`/`handoff_from` | — |
| **D3 交付闭环** | **已通过（Wave 3 收口）** | ConPTY UTF-8 安全截断、`git_setup` 目录 Junction（`mklink /J`）+`.cmd` 无黑框执行、自动与手动 `checkpoint::Command::Create` 均落库 `chat_checkpoint`、`diff.rs` staged+untracked+Commit（保留用户身份）/Push/PR（`CREATE_NO_WINDOW`）/批注发回、`FilesDrawer` 路径修复与插入草稿 | — |
| **D4 交互重构** | **已通过（Wave 2.5）** | Claude `AskUserQuestion`/`ExitPlanMode`/`thinking`/`tool_result`（含 `type == "user"` 与对象序列化）、Codex `permissions`（空对象回退 `requested`+turn/session 范围）/`elicitation`/`outputDelta`、`ChatDelta` 带 `role`/`kind`、PNG/JPEG/WebP 魔数校验+Codex 图片输入+7 天清理、`ComposerAssist` 计数复位+`/` 命令、`ManagedGrid` 聚焦/格内发送/审批 | — |
| **D5 多 Agent 编排** | **已通过（Wave 3）** | `workflow.rs`+`runs.rs` 持久化 `workflow_template`/`workflow_run`、`agent_task`/`media_draft` 派发与 `human_gate` 接入 Inbox、`board/fanout.rs` 隔离 worktree 竞速对比/采纳合并/清理、`store/members.rs`+`RoleList.tsx` 改名/归档/内置 5 角色绑定/自定义 `commander_prompt`、`parallel` 1..=16 | 非阻塞可选润色：自定义角色 CRUD、Workflow 面板改事件推送（当前 2.5s 轮询） |
| **D6 治理与自动化** | **已通过（Wave 4 收口）** | `permissions::review/record` 接入 `codex.rs`/`claude.rs`/`acp_session.rs` + `InteractionCard`/Inbox 作用域记住与拒绝原因、`triggers/scheduler.rs` CRUD/后台调度/强制只读+`Cooldown`/`daily_max`+`savepoint` 隔离、`github.rs`+`GitHubPanel.tsx` Issue/PR 列表与可选引擎隔离 worktree 启动 | 可选延后：外部 IM 桥接 |
| **D7 记忆与技能** | **已通过（Wave 3）** | `memory::context` 接入托管首轮与群组派活、`project_memory_pref` `auto_inject`+共享/私有切换+symlink 校验+原子写、`tools_ext.rs` 真实检索 `core.md`+`topics/*.md`、`skills.rs` 全局+项目扫描+`project_skill_pref` 开关+`/skill` 完整注入+任务蒸馏落盘 | 非阻塞可选润色：`MemoryPanel` 增加 `topics/*.md` 浏览器 |
| **D8 自有资产打通** | **已通过（Wave 3 收口）** | `HudStateManager` 接入 `Workspace`、按原生会话去重归因防止 N 倍重复计数、无数据严守 `unknown`、预算 UI（带 `key={room.id}`）、浏览器扩展冷启动缓冲与自动拉起工作台、HUD 镜像与点击 `workspace-managed:` 回跳工作台 | — |
| **D9 跨端远程** | **已通过（Wave 4）** | `cert.rs`+`auth.rs`+`server.rs`+`http.rs`+`websocket.rs`+`api.rs`+`events.rs` 默认关闭 HTTPS+WSS 安全网关与高危远程拦截；`RemoteConsole.tsx`+`qr.ts`+`windows/remote/mobile/*` 编译期白名单移动 PWA 控制台；`ssh.rs`+`RemoteHosts.tsx`+`migrations.rs` SSH 持久化与只读 Git 巡检；`relay.rs`+`relay/transport.rs`+`RelaySettings.tsx` E2EE 密文信封与传输 | — |
| **D10 多模态闭环** | **已通过（Wave 3）** | `media/provider.rs` 真实读取发送 `source_path` 本地参考图+可配 `model`/`resolution`/`duration`/1..=4 张原子配额、OpenAI-compatible 图片供应商+Credential Manager 加密存储、`media/stream.rs` loopback HTTP Range `206` 视频流式播放、`media/transfer.rs`+`dimensions.rs` 尺寸解析防越界导出并通知编码成员 | — |

### 4) 接下来怎么做：分波次执行指南

`feat/ws-10d-upgrade` 已严格按 **Wave 1 → Wave 4** 顺序完成全部 10 个维度开发与验收并合入 `main`：

- **Wave 1 · 立即止血 `[已完成并通过验收：c9da681]`**：清零 B1–B5 全部 5 项 P0 阻断缺陷，446 单测与 0 Clippy 警告通过。
- **Wave 2 + Wave 2.5 · 核心产品闭环 `[已完成并通过验收：251b462, 19b2c44]`**：打通 D2（ACP Driver/流式/交接）、D3（Worktree Junction/自动 Checkpoint/Diff+PR/Files）、D4（Claude+Codex 协议交互卡/思考/工具结果/多图输入/分屏互动）、D8（Ledger 去重归因/配额预算/扩展直通工作台/HUD 双向跳转），465 单测与 0 Clippy 警告通过。
- **Wave 3 · P2 编排与资产护城河 `[已完成并通过验收：267e494]`**：收口 Wave 2.5 2 项遗留，完整落地 D5（Workflow 持久化/门控、Fan-out 对比采纳清理、成员/角色治理）、D6（权限记忆全引擎接线、只读定时触发器、GitHub Issue/PR 面板）、D7（项目记忆注入/检索、全局+项目 Skills 开关与蒸馏）与 D10（本地参考图/多参数/OpenAI-compatible/Range 视频流/导出通知编码成员），474 单测、1313 i18n 键与 0 Clippy 警告通过。
- **Wave 4 · P3 独立远控阶段 `[已完成并通过验收：a8e2550，已合入 main]`**：收口 Wave 3 2 项微调，完整落地 D9（默认关闭且默认绑定 `127.0.0.1` 的 HTTPS+WSS 安全网关、多 Sink 事件订阅与断线补发、编译期白名单移动 PWA 与零依赖 QR、SSH `remote_host` 持久化与只读 Git 巡检、X25519+HKDF+AES-256-GCM E2EE 中继信封与 HTTPS/WSS 传输层），481 单测、1375 i18n 键与 0 Clippy 警告通过，`workspace/` 全目录 0 处 `allow(dead_code)` 残留。

---

## 0. 全局执行公约（所有执行 Agent 开工前必读）

### 0.1 当前工作台源码地图

| 层级 | 关键文件与职责 |
| :--- | :--- |
| 前端入口与窗体 | [App.tsx](../apps/desktop/src/App.tsx)（`view === "workspace"`）、[workspace_window.rs](../apps/desktop/src-tauri/src/standalone_windows/workspace_window.rs)（`hud-workspace` 窗口） |
| 工作台 UI 组件 | [WorkspaceWindow.tsx](../apps/desktop/src/windows/workspace/WorkspaceWindow.tsx)、[StagePanels.tsx](../apps/desktop/src/windows/workspace/StagePanels.tsx)、[Coordination.tsx](../apps/desktop/src/windows/workspace/Coordination.tsx)、[MediaPanel.tsx](../apps/desktop/src/windows/workspace/MediaPanel.tsx)、[workspace.css](../apps/desktop/src/windows/workspace/workspace.css) |
| 后端命令与调度 | [workspace.rs](../apps/desktop/src-tauri/src/workspace.rs)、[worker.rs](../apps/desktop/src-tauri/src/workspace/worker.rs)、[toolset.rs](../apps/desktop/src-tauri/src/workspace/toolset.rs)、[git.rs](../apps/desktop/src-tauri/src/workspace/git.rs)、[picker.rs](../apps/desktop/src-tauri/src/workspace/picker.rs) |
| 托管会话运行时 | [managed.rs](../apps/desktop/src-tauri/src/workspace/managed.rs)、[codex.rs](../apps/desktop/src-tauri/src/workspace/managed/codex.rs)、[claude.rs](../apps/desktop/src-tauri/src/workspace/managed/claude.rs)、[rpc.rs](../apps/desktop/src-tauri/src/workspace/managed/rpc.rs) |
| 持久化 SQLite | [store.rs](../apps/desktop/src-tauri/src/workspace/store.rs)、[coordination.rs](../apps/desktop/src-tauri/src/workspace/store/coordination.rs)、[chats.rs](../apps/desktop/src-tauri/src/workspace/store/chats.rs)、[media.rs](../apps/desktop/src-tauri/src/workspace/store/media.rs)、[projects.rs](../apps/desktop/src-tauri/src/workspace/store/projects.rs) |
| 多模态生成引擎 | [media.rs](../apps/desktop/src-tauri/src/workspace/media.rs)、[key_windows.rs](../apps/desktop/src-tauri/src/workspace/media/key_windows.rs)、[provider.rs](../apps/desktop/src-tauri/src/workspace/media/provider.rs) |
| 主程序可复用资产 | [listing.rs](../apps/desktop/src-tauri/src/mcp/listing.rs)、[messages.rs](../apps/desktop/src-tauri/src/mcp/messages.rs)、[acp.rs](../apps/desktop/src-tauri/src/mcp/clients/acp.rs)、[inspector.rs](../apps/desktop/src-tauri/src/inspector.rs)、[ledger.rs](../apps/desktop/src-tauri/src/commands/ledger.rs)、[lan/mod.rs](../crates/hud-core/src/lan/mod.rs)、[jump_back.rs](../crates/hud-platform-win/src/jump_back.rs) |

### 0.2 仓库 5 条硬性红线（每次提交前必须全部通过）

1. **单文件行数上限 ≤ 333 行**（见 [check-file-size.mjs](../scripts/check-file-size.mjs)）  
   - 扫描范围：`crates/`、`apps/desktop/src/`、`apps/desktop/src-tauri/src/`（不含 Rust 内联 `#[cfg(test)] mod ...` 与独立测试文件）。  
   - 严禁往 `WorkspaceWindow.tsx`、`workspace.rs`、`store.rs` 等已有文件继续堆砌长逻辑；所有新功能必须按子域拆分到独立小文件（建议控制在 150–280 行）。
2. **平台边界隔离**（见 [check-platform-boundary.mjs](../scripts/check-platform-boundary.mjs)）  
   - 共享 Rust 代码（`hud-core`、`hud-l10n`、`hud-hook` 及桌面端非平台目录）**禁止**使用 `cfg!(windows)` 或在函数/语句级写 `#[cfg(target_os = "windows")]`；只允许在 `mod` 或 `use` 选择器正上方使用 `#[cfg(...)]`。  
   - Windows Win32 API（如 Job Object、ConPTY、ACL、凭据管理器、窗口聚焦）必须放进 `crates/hud-platform-win` 或命名为 `*_windows.rs` / `windows/` 的模块中。
3. **三语 i18n 严格同步**（见 [check-i18n.mjs](../scripts/check-i18n.mjs)）  
   - `locales/zh-CN.json`、`locales/en.json`、`locales/ja.json` 的键集合与 `{{placeholder}}` 占位符必须 100% 一致，且不允许空字符串值。任何前端 UI 新增文案或后端 `hud_l10n::tr` 键必须同步补全三语。
4. **SQLite 增量迁移与安全底线**  
   - 所有 `workspace.sqlite` 表结构升级必须支持**幂等前向迁移**（先检查 `PRAGMA user_version` 或 `pragma_table_info`，不可破坏现有用户的项目/房间/任务/聊天历史）。  
   - 敏感凭据（API Key、Webhook Secret、IM Bot Token、Git PAT）只能存 Windows Credential Manager（复用 `hud_core::agents::crypto` 与 [key_windows.rs](../apps/desktop/src-tauri/src/workspace/media/key_windows.rs) 模式），禁止明文落入 `workspace.sqlite` 或日志。
   - 一切文件系统读写/执行工作目录必须通过 `git::contains` + `canonicalize` 校验边界；私有目录和附件文件必须调用 `hud_platform_win::acl::{private_directory, private_file}`。
5. **标准验收命令清单**  
   - **前端与结构检查**：`npm --prefix apps/desktop run check`（依次跑 `check:platform`、`check:i18n`、`check:size`、`tsc --noEmit && vite build`）  
   - **Rust 测试与静态检查**：  
     - `cargo test --workspace --locked`  
     - `cargo test -p agent-hud --bin agent-hud --locked`（注意 `apps/desktop/src-tauri/Cargo.toml` 中 `lib.test = false`，桌面端单元测试位于 bin 目标）  
     - `cargo clippy --workspace --all-targets --locked`  
     - `git diff --check`  
   - **独立 worktree 隔离运行验收**：设置 `$env:AGENT_HUD_DATA_DIR = "<独立绝对路径>"` 后启动构建产物与测试用 MCP 客户端，确保不污染本机日常数据目录与单实例锁。

---

## 1. 总控分工矩阵、依赖图与并行协作规范

### 1.1 十个维度总览表

| 编号 | 维度名称 | 优先级 | 前置依赖 | 可并行对象 | 主要改动模块 | 核心标杆参考 |
| :--- | :--- | :---: | :--- | :--- | :--- | :--- |
| **D1** | 底层运行时升级（常驻进程池 + 事件流 + Steer） | **P0** | 无 | D2(前端拆包前), D10 | `workspace/events.rs`, `workspace/managed/pool.rs`, `workspace/worker.rs`, `useWorkspaceEvents.ts` | `pingdotgg/t3code`, `alma.now`/`herdr`, `getpaseo/paseo`, `OpenMausBot` |
| **D2** | 全客户端接入 + ACP 驱动 + 跨 Harness 交接 | **P0** | 无（与 D1 池接口对齐） | D1, D8 | `workspace.rs`, `mcp/listing.rs`, `mcp/messages.rs`, `managed/driver.rs`, `managed/acp.rs`, `handoff.rs` | `makecindy/cindy`, `pingdotgg/t3code`, `ekko-studio`, `OpenMausBot` |
| **D3** | 代码交付闭环（Worktree/Checkpoint/Diff/PR/终端） | **P1** | D1（事件流） | D4, D7, D10 | `workspace/git*.rs`, `checkpoint.rs`, `diff.rs`, `files.rs`, `terminal.rs`, `DiffPanel.tsx`, `TerminalDock.tsx` | `pingdotgg/t3code`, `stablyai/orca`, `vibe-kanban`, `getpaseo/paseo`, `stravu/crystal` |
| **D4** | 对话与交互重构（富渲染/协议卡/多模态/多视图） | **P0/P1** | D1（增量事件） | D3, D5, D10 | `store/chats.rs`, `MessageCard.tsx`, `InteractionCard.tsx`, `WorkspaceComposer.tsx`, `KanbanView.tsx` | `alma.now`, `OpenMausBot`, `vibe-kanban`, `cmux` |
| **D5** | 多 Agent 编排引擎（黑板/竞速/角色/DAG 流水线） | **P2** | D1, D2, D3(Worktree) | D6, D7, D8 | `toolset.rs`, `fanout.rs`, `workflow.rs`, `store/coordination.rs`, `FanoutComparePanel.tsx`, `WorkflowView.tsx` | `makecindy/cindy`, `ekko-studio`, `stablyai/orca`, `emdash`, `alma.now` |
| **D6** | 权限治理、统一收件箱与事件触发器 | **P1/P2** | D1, D2, D4(交互卡) | D5, D7, D8 | `permissions.rs`, `triggers.rs`, `integrations/`, `AttentionPanel.tsx` | `OpenMausBot`, `stablyai/orca`, `makecindy/cindy` |
| **D7** | 项目持久记忆（Memory）与技能中心（Skills） | **P2** | D2（引擎注入边界） | D3, D5, D6, D8 | `memory.rs`, `skills.rs`, `toolset.rs`, `SkillsPanel.tsx`, `MemoryPanel.tsx` | `makecindy/cindy`, `ekko-studio`, `multica-ai/multica` |
| **D8** | 打通自有王牌资产（Ledger 成本/额度/扩展/HUD） | **P0/P1** | D1, D2（全客户端） | D3, D4, D7 | `budget.rs`, `inspector.rs`, `mcp/listing.rs`, `RailStrip`/`DrawerView` 联动 | 本仓库 `hud-core/ledger`, `account_monitor`, `browser-extension`, `stablyai/orca` |
| **D9** | 跨端远程操控与多机协同（LAN/PWA/SSH/E2EE） | **P3** | D1, D3, D6 | D10 | `crates/hud-core/src/lan/`, `workspace/remote/`, `windows/remote/`, SSH 通道 | `pingdotgg/t3code`, `getpaseo/paseo`, `slopus/happy`, `stablyai/orca`, `ekko-studio` |
| **D10** | 多模态创意与工程闭环（多供应商/原位播/入库） | **P2** | D1（事件推进度） | D3, D4, D5 | `workspace/media/`, `MediaPanel.tsx`, `MediaGallery.tsx`, `toolset.rs` | 本仓库 `workspace/media`, `alma.now`, `ekko-studio` |

### 1.2 依赖关系图

```mermaid
flowchart TD
    D1["D1: 常驻进程池 + 事件总线 + Steer"] --> D3["D3: Worktree/Checkpoint/Diff/PR/终端"]
    D1 --> D4["D4: 富渲染/完整协议卡/多视图"]
    D1 --> D8["D8: 打通 Ledger/额度/扩展/HUD"]
    D2["D2: 全客户端接入 + ACP + 跨引擎交接"] --> D5["D5: 共享黑板/竞速Fan-out/角色/DAG"]
    D2 --> D6["D6: 权限治理/统一Inbox/触发器"]
    D2 --> D7["D7: 项目持久记忆 + Skills 中心"]
    D2 --> D8
    D3 --> D5
    D4 --> D6
    D1 --> D10["D10: 多模态创意与工程资产闭环"]
    D1 --> D9["D9: LAN/PWA 远程/SSH/E2EE 中继"]
    D3 --> D9
    D6 --> D9
```

### 1.3 多 Agent 并行开发防冲突约定

1. **Git Worktree 隔离**：每名执行 Agent 从集成基线分支切出独立分支与 worktree（例如 `feat/ws-d1-runtime`、`feat/ws-d2-drivers`）。
2. **SQLite 迁移去冲突机制**：在 `workspace/store.rs` 旁新建 `workspace/store/migrations.rs`，**严禁**依赖单一递增整数硬编码冲突，改为采用**幂等命名迁移表** `schema_migrations(name TEXT PRIMARY KEY, applied_at INTEGER NOT NULL)`（例如 `"d1_chat_queue_v1"`、`"d2_bot_client_v1"`、`CREATE TABLE IF NOT EXISTS` + `pragma_table_info` 列存在性检查）。任意顺序合并分支均不会产生版本号碰撞。
3. **Action 枚举子域嵌套**：参考 [workspace.rs#L80-L83](../apps/desktop/src-tauri/src/workspace.rs#L80-L83) 现有的 `Managed { action }`、`Media { action }` 模式，新增 `Git`, `Diff`, `Terminal`, `Memory`, `Skills`, `Trigger`, `Remote` 等子域嵌套枚举，避免修改同一段 `match` 导致大量合并冲突。
4. **前端样式模块化**：禁止无限制追加 [workspace.css](../apps/desktop/src/windows/workspace/workspace.css)，新面板样式新建独立 CSS（如 `diff.css`, `terminal.css`, `kanban.css`）由对应组件引入。

---

## 2. 十个维度详细执行方案

---

### D1 · 底层运行时升级：常驻进程池 + 增量事件总线 + 即时唤醒 + Steer/排队

#### 【做什么】目标与现状缺口
- **现状痛点**：
  1. [managed.rs#L183-L210](../apps/desktop/src-tauri/src/workspace/managed.rs#L183-L210) 与 [rpc.rs#L136-L140](../apps/desktop/src-tauri/src/workspace/managed/rpc.rs#L136-L140) 每轮对话都新启动 `codex app-server` 或 `claude` 子进程并在回合结束 `Drop::drop` 强杀，冷启动慢（3–8 秒）且无法保持 MCP/内存热状态。
  2. [WorkspaceWindow.tsx#L75](../apps/desktop/src/windows/workspace/WorkspaceWindow.tsx#L75)（2300ms）、[StagePanels.tsx#L45-L60](../apps/desktop/src/windows/workspace/StagePanels.tsx#L45-L60)（2000ms/700ms）、[MediaPanel.tsx#L35](../apps/desktop/src/windows/workspace/MediaPanel.tsx#L35)（2300ms）通过 4 个 `setInterval` 轮询全量快照；[worker.rs#L44](../apps/desktop/src-tauri/src/workspace/worker.rs#L44) 每 2 秒才轮询一次派发。
  3. [StagePanels.tsx#L143](../apps/desktop/src/windows/workspace/StagePanels.tsx#L143) 在 `running` 状态下禁用输入框，用户无法在运行中插话纠偏（`steer`）或排队下一条消息。
- **目标**：实现托管进程空闲复用（默认 TTL 15 分钟）、毫秒级事件驱动推送替代轮询、派发 Worker 即时唤醒、运行中支持 `Steer` 与 `Queue`，并抽象事件发射边界为 D9 独立后台 Daemon 铺路。

#### 【架构与数据设计】
1. **SQLite 新增表（迁移键 `"d1_runtime_v1"`）**：
   - `chat_queue(id TEXT PRIMARY KEY, chat TEXT NOT NULL REFERENCES managed_chat(id), request TEXT NOT NULL, text TEXT NOT NULL, mode TEXT NOT NULL DEFAULT 'queue', created_at INTEGER NOT NULL, UNIQUE(chat, request))`
   - `workspace_event_log` 可不做持久化，仅在内存维护定长环形缓冲区（最近 500 条带单调 `seq: u64` 的事件），用于前端重连补齐。
2. **Rust 事件枚举（`workspace/events.rs`）**：
   ```rust
   #[derive(Clone, Serialize)]
   #[serde(tag = "type", rename_all = "snake_case")]
   pub enum WorkspaceEvent {
       ChatDelta { seq: u64, chat: String, key: String, delta: String },
       ChatItem { seq: u64, chat: String, item: Value },
       ChatState { seq: u64, chat: String, status: String, detail: Option<String>, approval: Option<Value> },
       RoomChanged { seq: u64, room: String },
       TaskUpdated { seq: u64, room: String, task: String },
       MediaUpdated { seq: u64, room: String, job: String },
       AttentionChanged { seq: u64 },
   }
   ```
   通过 `EventSink` trait 抽象（`TauriEventSink` 调 `app.emit_to("hud-workspace", "workspace://event", &ev)`，后续 D9 可挂载 `WsEventSink`）。
3. **新增 `Action` 与 `managed::Action`**：
   - `managed::Action::Steer { chat, request, text }`（运行中向当前回合注入纠偏指令；引擎不支持 steer 时回退为写入 `chat_queue`）
   - `managed::Action::Queue { chat, request, text }` / `CancelQueued { chat, id }`
   - `Workspace::wake_worker()` 在 `assign` / `delegate` / `report` / `retry_offline` / `update_policy` 时立即触发 `tokio::sync::Notify`。

#### 【要怎么做】
1. **Windows Job Object 防孤儿进程（`crates/hud-platform-win/src/process_job.rs`）**：
   - 封装 Windows `CreateJobObjectW` + `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` + `AssignProcessToJobObject`，导出跨平台安全包装（非 Windows stub 在 `crates/hud-core` 或 `hud_platform_win` 对应位置）。
   - 确保托管子进程及其派生子进程（如 Agent 执行的 npm/cargo 子进程）在会话关闭或主程序异常退出时全部干净回收。
2. **构建事件总线与即时唤醒（`apps/desktop/src-tauri/src/workspace/events.rs`, 改造 `worker.rs`）**：
   - 在 `Workspace` 结构体挂载 `EventBus` 与 `Arc<tokio::sync::Notify>`。
   - `store.rs` 与 `chats.rs` 的写入操作完成后通过 `EventBus::emit(...)` 发增量事件（注意先释放 SQLite 写事务再 emit，避免锁持有期间阻塞）。
   - 改造 `worker.rs`：用 `tokio::select!` 监听 `notify.notified()` 与 `tokio::time::interval(5s)` 兜底扫描；处理 `queued` 任务与 `claim_notice` 回流。
3. **改造托管会话为常驻池（`workspace/managed/pool.rs`, 修改 `managed.rs`, `codex.rs`, `claude.rs`, `rpc.rs`）**：
   - `Pool` 按 `chat_id` 持有 `LiveSession { engine, tx_cmd, last_active, state }`。
   - **Codex**：单条 `codex app-server --listen stdio://` 进程在首次 `thread/start` 或 `thread/resume` 后保持存活；新回合直接发送 `turn/start`；用户运行中发 `Steer` 时调用 `turn/steer`（若版本不支持或无活跃 turnId 则提示并入 `chat_queue`）；空闲超过 15 分钟由后台 reaper 优雅关闭进程（保留 `native` threadId 下次自动 `thread/resume`）。
   - **Claude Code**：支持长生命周期 `stream-json` 双向通信；首轮完成后不 `drop(pipe)`，下一轮直接向同一 stdin 写入 `{"type":"user", ...}`；收到 `Steer` 时若 Claude 当前不支持 mid-turn 注入，自动落入 `chat_queue` 并在 `result` 到达后无缝消费下一条。
4. **前端增量订阅改造（新增 `apps/desktop/src/windows/workspace/useWorkspaceEvents.ts`，精简 `WorkspaceWindow.tsx`, `StagePanels.tsx`, `MediaPanel.tsx`）**：
   - 监听 `workspace://event`，按 `seq` 去重并做局部 State patch（`ChatDelta` 直接追加到对应消息气泡，避免整列表重查）；
   - 将原 700ms/2000ms/2300ms 轮询替换为：首次加载全量 `snapshot` + 事件流驱动 + 30 秒低频一致性校验（窗口失焦时暂停校验）。
   - 在 `StagePanels.tsx` 解除 `running` 时的输入框禁用：保留 `Stop` 按钮，旁边提供 `插话 (Steer)` / `排队` 按钮及待发队列胶囊条（可取消排队）。

#### 【参考项目源码指南】
- **`pingdotgg/t3code`**：参考 `apps/server` 的事件溯源与独立线程驱动模型、`packages/contracts` 统一增量事件契约定义、`packages/client-runtime` 前端增量归并（Reducer）逻辑。改造点：T3 Code 用 Node/WS，Agent HUD 用 Rust `tokio::sync::broadcast` + Tauri Event，且需保留本地 SQLite 事务幂等性。
- **`alma.now` + `herdr` / `herdr-core`**：参考 Rust 后台进程保活与断连重连恢复视图的职责划分。
- **`milind-soni/OpenMausBot`**：参考 `server/index.ts` 单事件总线推送 + 前端统一状态归约器（Reducer）模式，避免多组件各自轮询产生状态撕裂。
- **`getpaseo/paseo`**：参考 `packages/server` 将“业务内核（Core/Store/Runtime）”与“UI 传输壳”彻底解耦的分层方式。

#### 【风险与避坑清单】
- **Windows 管道死锁与缓冲**：`rpc.rs` 读取 stdout 行上限当前为 16 MiB，常驻进程下若 Agent 输出超大 JSON（如大文件读入）切勿截断导致 JSON 解析失败；大文本应走流式截断或旁路提示。
- **进程句柄泄漏 / 僵尸进程**：切换 `cwd`、修改引擎配置或关闭项目时，必须先 `pool.evict(&chat_id)` 销毁关联常驻进程，否则 Windows 下会因进程占用目录句柄导致后续 `git worktree remove` 或删目录报 `Access Denied (os error 5)`。
- **事件乱序与前端状态竞态**：`ChatDelta` 事件必须带单调递增 `seq`；前端收到 `snapshot` 时记录当时最高 `seq`，忽略 `ev.seq <= snapshotSeq` 的陈旧增量事件。

#### 【验收标准与测试清单】
1. 单元测试：`pool.rs` 复用同一测试桩进程连续执行 3 轮对话，验证第 2、3 轮不重新 spawn 进程且空闲 TTL 到期后正确回收；`chat_queue` 在回合结束后自动消费下一条。
2. 隔离验证：在 `AGENT_HUD_DATA_DIR` 下跑托管会话，Chrome/WebView2 DevTools Network/IPC 面板确认不再有 700ms/2300ms 高频全量 `snapshot` 请求，流式打字延迟 < 100ms。
3. 回归验证：`npm --prefix apps/desktop run check`、`cargo test -p agent-hud --bin agent-hud --locked` 全部通过。

---

### D2 · 全客户端统一接入 + ACP 通用托管驱动 + 跨 Harness 无损交接

#### 【做什么】目标与现状缺口
- **现状痛点**：
  1. [workspace.rs#L194-L203](../apps/desktop/src-tauri/src/workspace.rs#L194-L203)（`Candidates`）、[workspace.rs#L262-L268](../apps/desktop/src-tauri/src/workspace.rs#L262-L268)（`OpenSession`）、[listing.rs#L6-L27](../apps/desktop/src-tauri/src/mcp/listing.rs#L6-L27)（`workspace_attention`/`workspace_cwd`）、[messages.rs#L39-L48](../apps/desktop/src-tauri/src/mcp/messages.rs#L39-L48)（`workspace_sender`）5 处硬编码仅支持 `AgentKind::Codex` 及 UUID 会话 ID，导致主程序已支持的 Claude Code、Cursor、TRAE、WorkBuddy、Pi、OpenCode、DeepSeek、Kimi 全部无法被邀请进项目群聊。
  2. 托管会话仅支持 `codex` 与 `claude-code` 两个分支，无法选模型/思考深度/沙箱等级；且 [claude.rs#L57](../apps/desktop/src-tauri/src/workspace/managed/claude.rs#L57) 传入 `--strict-mcp-config`，清除了用户原本配置的其他 MCP 服务器。
  3. 仓库 [mcp/clients/acp.rs](../apps/desktop/src-tauri/src/mcp/clients/acp.rs) 与 [crates/hud-core/src/agents/antigravity/acp/](../crates/hud-core/src/agents/antigravity/acp/mod.rs) 已有成熟 ACP 协议实现，但工作台托管引擎完全没有复用。
- **目标**：全客户端可入群互派与跳转；建立统一 `ManagedDriver` 插件架构并接入 ACP 通用驱动；支持会话级模型/思考强度/权限配置；实现一键跨 Harness 上下文交接（Handoff）。

#### 【架构与数据设计】
1. **SQLite 增量迁移（迁移键 `"d2_multi_harness_v1"`）**：
   - `bot` 表新增列：`client TEXT NOT NULL DEFAULT 'codex'`（区分原生客户端与 `managed` / `media`）。
   - `managed_chat` 表新增列：`model TEXT`、`reasoning_effort TEXT`、`sandbox_mode TEXT NOT NULL DEFAULT 'workspace-write'`、`approval_policy TEXT NOT NULL DEFAULT 'on-request'`、`system_prompt TEXT`、`handoff_from TEXT`。
2. **统一驱动接口（`workspace/managed/driver.rs`）**：
   - 定义 `EngineSpec { id, label, capabilities: EngineCaps, models }` 与 `ManagedDriver` trait（支持 `start_or_resume`、`send_turn`、`steer`、`interrupt`、`decide_approval`、`answer_question`）。
   - 支持引擎列表：`codex`、`claude-code`、以及通过 ACP 接入的 `gemini-cli`、`qwen-code`、`opencode`、`antigravity`、`pi`、`kimi-cli`（按本机实际探测可用性动态展示）。
3. **跨引擎交接结构（`workspace/handoff.rs`）**：
   - `Action::Handoff { room: String, chat: String, target_engine: String, target_model: Option<String>, replace_member: bool }`。
   - 生成标准化 Handoff Prompt Bundle（原任务目标 + 最近 N 轮关键结论 + 当前 `git status` + `git diff --stat` + 未完成待办），在新引擎的首次回合中作为系统上下文注入。

#### 【要怎么做】
1. **放开工作台全客户端邀请与互派限制**：
   - 修改 [listing.rs](../apps/desktop/src-tauri/src/mcp/listing.rs) 与 [messages.rs](../apps/desktop/src-tauri/src/mcp/messages.rs)：
     - `workspace_cwd`、`workspace_sender`、`workspace_attention` 取消 `AgentKind::Codex` 与 `Uuid::parse_str` 限制，改为校验“会话存在、非子会话、且 `host.delivery_enabled(session, &prefs)` 为真”（外部客户端 ID 形如 OpenCode/Pi/Claude 会话 ID 均合法）。
   - 修改 [workspace.rs](../apps/desktop/src-tauri/src/workspace.rs)：
     - `Candidates` 使用 `host.delivery_sessions()`（即 `host.user_sessions()` 同源逻辑）过滤 `cwd` 落在 `git::checkout_paths(root)` 内、且具备投递能力或用户显式允许勾选“仅只读旁听”的所有客户端会话；返回 `client`、`surface`、`reachable`、`reason` 字段。
     - `OpenSession` 改造为分发器：Codex 走 `open_codex_thread`，其余客户端调用 `hud_platform_win::jump_back`（按会话 `pid` / 窗口标题 / `cwd` 激活对应客户端窗口，失败时给出明确提示）。
2. **修复 Claude Code MCP 合并与开放参数配置**：
   - 新建 `workspace/managed/mcp_merge.rs`：当启动 Claude Code 托管会话时，安全读取用户 `~/.claude.json` 与项目 `<cwd>/.mcp.json` 中的 `mcpServers`，与工作台注入的 `agent-hud` 条目合并为临时 JSON（放私有目录）再传给 `--mcp-config`，避免 `--strict-mcp-config` 误杀用户自配工具（同时过滤掉同名 `agent-hud` 旧项防冲突）。
   - 在 `codex.rs` 与 `claude.rs` 中应用 `managed_chat` 的 `model`、`reasoning_effort`、`sandbox_mode`、`approval_policy`、`system_prompt`。
3. **抽取并接入通用 ACP 托管驱动（`workspace/managed/acp.rs`）**：
   - 复用 `hud_core::agents::antigravity::acp::wire` 与 `mcp/clients/acp.rs` 的探测/握手逻辑，封装通用 ACP 驱动（适配标准 ACP JSON-RPC：`initialize` → `session/new` / `session/load` → `session/prompt` → 流式 `session/update` 通知 → `session/request_permission` 转发到工作台审批卡 → `session/cancel`）。
   - **注意平台边界**：进程启动与锁文件复用 `hud_core::agents::antigravity::acp::own` 模式，不引入散落的 `#[cfg(windows)]`。
4. **实现跨 Harness 交接与前端升级（`workspace/handoff.rs` + `StagePanels.tsx` 拆分 `ManagedCreateForm.tsx`）**：
   - 新建 `ManagedCreateForm.tsx`：提供引擎下拉（按本机已安装自动标出“可用/未安装”）、模型选择（读取 `list_models`）、思考深度、权限模式、Worktree 选择、可选角色预设。
   - 在托管会话顶栏加 **「交接给其他引擎 (Handoff)」** 按钮弹窗：选目标引擎/模型、勾选是否附带 Git Diff 摘要、是否替代原群成员席位（若替代则更新或新建 `bot` 并保留同一 `cwd`）。

#### 【参考项目源码指南】
- **`makecindy/cindy`**：重点参考其 **Multi-Harness Continuity** 设计——如何把任务目标、上下文摘要、工作区状态序列化为引擎无关的 Handoff Envelope，实现 Claude Code ↔ Codex ↔ Pi 中途切换不断片。
- **`pingdotgg/t3code`**：参考多 Provider CLI 统一契约（`packages/contracts`）以及 ACP 客户端生态接入清单。
- **`EKKOLearnAI/ekko-studio`**：参考其对 8+ 种 Agent Runtime（Claude/Codex/OpenCode/Qwen/Kimi/Hermes/Pi）做统一前端展示的同时，保留各引擎专属配置与记忆边界的隔离设计。
- **`milind-soni/OpenMausBot`**：参考 `server/drivers/` 驱动注册表（Driver Registry）和单驱动缺失时优雅降级为“不可用 + 提示原因”而不影响其余引擎。

#### 【风险与避坑清单】
- **非 Codex 客户端路径格式差异**：WSL 下的客户端（如跑在 WSL 里的 Claude Code / OpenCode）返回 `/mnt/e/...` 路径，Windows 原生返回 `E:\...`；必须在 `git::contains` 之前统一用 `hud_platform_win::wsl` 做路径归一化，否则 WSL 会话会被误判为“不在项目目录”。
- **ACP 客户端版本碎片化**：各 CLI 对 ACP `session/load` 和权限回调字段支持度不一，参考 `crates/hud-core/src/agents/antigravity/acp/matrix.rs` 为每个 ACP 引擎维护能力矩阵，不支持 `session/load` 的引擎回退为新会话 + Handoff 摘要注入。
- **Claude MCP 合并安全**：若读取 `~/.claude.json` 或 `.mcp.json` 失败（格式损坏），应降级仅注入 `agent-hud` 并发一条非阻断警告，不可因此阻塞启动。

#### 【验收标准与测试清单】
1. 单测：`Candidates` / `workspace_sender` / `workspace_cwd` 对模拟的 Claude Code、Cursor、OpenCode、WSL 路径会话均能正确通过项目边界校验；非项目路径仍严格拦截。
2. 单测：Claude MCP 合并器能保留用户已有 MCP server 并将 `agent-hud`（带 `AGENT_HUD_MANAGED_TOKEN`）正确覆盖合并。
3. 隔离验证：在真实工作区同时邀请 1 个外部 Claude Code 会话 + 1 个托管 Codex 会话 + 1 个 ACP 会话入群互派任务并成功返回；测试一次 `Codex → Claude Code` Handoff，确认新会话直接继承工作区改动并继续推进。

---

### D3 · 代码交付闭环：Worktree 全生命周期 + Per-Turn Checkpoint + Diff 审查与批注 + PR + 文件树与终端

#### 【做什么】目标与现状缺口
- **现状痛点**：
  1. [git.rs](../apps/desktop/src-tauri/src/workspace/git.rs) 只有 `list` 和固定命名基于 `HEAD` 的 `create`，无法自定义分支名/基线、无法删除/prune worktree、不显示脏文件数与领先/落后状态、不会同步 `.env` 或执行初始化脚本。
  2. 工作台完全没有 **Checkpoint 回滚**、**代码 Diff 查看与行内批注**、**一键 Commit/Push/PR**、**项目文件浏览** 和 **内嵌终端**。用户必须切回 IDE 才能看改动和跑测试。
- **目标**：让 Agent HUD 工作台从“纯对话派活面板”升级为完整的本地代码交付控制平面。

#### 【架构与数据设计】
1. **SQLite 增量迁移（迁移键 `"d3_delivery_loop_v1"`）**：
   - `worktree_meta(path TEXT PRIMARY KEY, room TEXT NOT NULL, branch TEXT, base_ref TEXT, setup_status TEXT, created_at INTEGER NOT NULL)`
   - `chat_checkpoint(id TEXT PRIMARY KEY, chat TEXT NOT NULL REFERENCES managed_chat(id), message_seq INTEGER, turn_key TEXT NOT NULL, before_ref TEXT, after_ref TEXT, files_changed INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL)`
   - `diff_comment(id TEXT PRIMARY KEY, room TEXT NOT NULL, worktree_path TEXT NOT NULL, file_path TEXT NOT NULL, line_num INTEGER NOT NULL, side TEXT NOT NULL, body TEXT NOT NULL, resolved INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL)`
2. **Rust 子模块（严格遵守 ≤333 行）**：
   - `workspace/git_ops.rs`（worktree 扩展创建、删除、prune、状态统计、分支列表）
   - `workspace/git_setup.rs`（解析并受信任执行 `.agent-hud/worktree.json`）
   - `workspace/checkpoint.rs`（基于临时 `GIT_INDEX_FILE` 的无侵入 Git Tree/Commit 快照与还原）
   - `workspace/diff.rs`（结构化 Diff 解析、Commit、Push、调用 `gh` CLI 建 PR、Merge）
   - `workspace/files.rs`（工作区文件树列举与受限文件只读预览）
   - `crates/hud-platform-win/src/conpty.rs` + `workspace/terminal.rs`（交互式终端会话管理，使用 `portable-pty` 或 Win32 ConPTY）
3. **新增子域 `Action` 路由**：
   - `Git { action: git_ops::Action }`（`Branches`, `Create`, `Remove`, `Prune`, `Status`, `TrustSetup`）
   - `Diff { action: diff::Action }`（`WorktreeDiff`, `TurnDiff`, `AddComment`, `SendCommentsToChat`, `Commit`, `GenerateCommitMsg`, `Push`, `CreatePr`, `Merge`）
   - `Checkpoint { action: checkpoint::Action }`（`List`, `Restore`）
   - `Files { action: files::Action }`（`Tree`, `Read`, `Search`）
   - `Terminal { action: terminal::Action }`（`Open`, `Write`, `Resize`, `Close`, `SendSelectionToChat`）

#### 【要怎么做】
1. **Worktree 全生命周期与 Setup Hook**：
   - 创建 worktree 支持输入 `branch`（可选自动slug化）与 `base_ref`（支持 `HEAD`/本地/远程分支）；删除前检查 `managed_chat` 无运行中回合且先 `pool.evict`，若存在未提交改动需前端二次确认（`force` 参数）；执行 `git worktree remove` + 可选 `git branch -D` + `git worktree prune`。
   - 新增 `.agent-hud/worktree.json` 解析（`{ "copyFiles": [".env"], "symlinkDirs": [], "setupCommands": ["pnpm install"] }`）：首次读取某仓库的 `setupCommands` 时，把配置内容 SHA-256 存入 `trusted_setup` 表，须用户在 UI 弹窗确认“信任并运行初始化脚本”后才执行，防止恶意仓库 RCE。
2. **Per-Turn 隐藏 Git Checkpoint**：
   - 在托管回合开始前与 `idle`/`failed` 结束时，使用临时索引文件（`env("GIT_INDEX_FILE", temp_index)`）执行 `git read-tree HEAD` → `git add -A` → `git write-tree` → `git commit-tree` → `git update-ref refs/agent-hud/checkpoints/<chat>/<seq>`，**绝对不触碰用户真实的 `.git/index` 或工作区历史**。
   - 当用户点击“回滚到此 Checkpoint”时，先自动为当前脏工作区打一个 `before-restore` 安全 Checkpoint，再将目标 ref 的 tree 检出恢复。
3. **Diff 审查器 + 行内批注 + 一键 PR（`workspace/diff.rs` + `DiffPanel.tsx`）**：
   - 后端分别返回变更文件列表（新增/修改/删除/增删行数）与单文件结构化 hunks（支持限制单文件最大 1MB 防二进制/Lock 文件卡死前端）。
   - 前端提供 Unified / Split 视图切换、点击代码行弹出批注框、攒齐多条批注后一键 **“发送全部评审意见给指定 Agent”**（自动拼装 `file:line + 代码上下文 + 批注正文`），修复后可一键标记 `resolved`。
   - 交付操作区支持：一键生成 Commit Message（调当前房间活跃托管引擎或只读摘要）、`git commit`、`git push -u origin <branch>`、检测本机 `gh auth status` 可用时一键 `gh pr create` 并回填 PR URL。
4. **文件浏览器与内嵌 ConPTY 终端**：
   - `apps/desktop/package.json` 引入 `@xterm/xterm` 与 `@xterm/addon-fit`（以及按需加载的代码高亮）；`apps/desktop/src-tauri/Cargo.toml` 引入 `portable-pty`（平台封装放在 `crates/hud-platform-win/src/conpty.rs`，保持 `check:platform` 零违规）。
   - 前端新增底部可折叠 **TerminalDock**（支持多标签、切换当前工作目录到选中 worktree、选中报错日志点击 **“发给 Agent 排错”**）与右侧可切换的 **Files 抽屉**（支持代码/Markdown/图片预览与一键 `@file` 填入输入框）。

#### 【参考项目源码指南】
- **`pingdotgg/t3code`**：核心参考其 **隐藏 Git Ref Per-Turn Checkpoint** 实现思路、“Edit from here” 无损时光机回退、Unified/Split Diff 审查与 Commit/Push/PR 一体化按钮设计。
- **`stablyai/orca`**：核心参考 **Diff 行内批注回流闭环**、**`xterm.js` + PTY 多标签终端** 与 worktree 绑定联动、以及 Worktree 列表的状态指标设计。
- **`BloopAI/vibe-kanban`**：参考其 Diff 审查面板交互与一键创建 PR 流程。
- **`stravu/crystal`（Nimbalyst）& Conductor**：参考新建 worktree 时复制 `.env` 等被 `.gitignore` 忽略的本地配置文件、以及处理 `node_modules`/`target` 复用的实践。

#### 【风险与避坑清单】
- **Windows 文件占用导致 `worktree remove` 失败**：Windows 下只要终端、MCP server、托管进程或文件预览还持有 worktree 内路径的当前目录句柄，删除就会报错。删除前必须：① 拒绝或先关闭绑定该 worktree 的终端与托管常驻进程；② 提供清晰的进程/句柄占用提示。
- **Checkpoint 仓库膨胀**：`refs/agent-hud/checkpoints/*` 长期累积会增加 Git 对象体积，必须在设置/Worktree 面板提供“保留最近 N 个 Checkpoint / 清理已删除会话的 Checkpoint Refs + `git gc --auto`”。
- **大仓库与超大 Lock 文件 Diff**：`pnpm-lock.yaml`、`Cargo.lock`、`dist/` 变动不能直接全量传给前端，后端默认折叠或按 `max_bytes = 200KB` 截断并标记 `truncated: true`。
- **Vite 打包体积警告**：`@xterm/xterm` 与语法高亮组件必须使用 `React.lazy()` 按需分包加载，避免主 bundle 膨胀。

#### 【验收标准与测试清单】
1. Rust 单测（用 `tempfile::TempDir` 创建真实临时 git 仓库）：测试自定义分支建 worktree、`worktree.json` 复制 `.env`、在脏工作区打 Checkpoint A → 修改/删文件 → 打 Checkpoint B → 恢复到 A 且确认真实 `git status` 和 `git index` 未被污染。
2. Rust 单测：路径穿越测试（`Files::Read` 传入 `../../Windows/System32/...` 必须被拒绝）。
3. 隔离验证：在 worktree 跑通“托管会话改代码 → Diff 面板加 2 条行内批注 → 一键回传修复 → 底部终端跑 `cargo test` 通过 → 一键 Commit”全链路。

---

### D4 · 对话与交互体验重构：富渲染 + 完整控制协议交互卡 + 多模态输入 + 多视图监控

#### 【做什么】目标与现状缺口
- **现状痛点**：
  1. [WorkspaceWindow.tsx#L234](../apps/desktop/src/windows/workspace/WorkspaceWindow.tsx#L234) 与 [StagePanels.tsx#L133](../apps/desktop/src/windows/workspace/StagePanels.tsx#L133) 全是裸文本 `<p>`，Markdown、代码块、Diff、工具输出全无格式。
  2. [claude.rs#L154](../apps/desktop/src-tauri/src/workspace/managed/claude.rs#L154) 将 `AskUserQuestion` 和 `ExitPlanMode` 标为 `allow = false` 无法响应；[codex.rs#L121-L126](../apps/desktop/src-tauri/src/workspace/managed/codex.rs#L121-L126) 将 `item/permissions/requestApproval` 与 `mcpServer/elicitation/request` 直接回传空/拒绝。
  3. [codex.rs#L253-L270](../apps/desktop/src-tauri/src/workspace/managed/codex.rs#L253-L270) 与 [claude.rs#L179-L183](../apps/desktop/src-tauri/src/workspace/managed/claude.rs#L179-L183) 只记录极简工具名，丢失了命令 stdout/stderr、修改文件路径列表、Thinking 过程。
  4. 切房间调用 [WorkspaceWindow.tsx#L102](../apps/desktop/src/windows/workspace/WorkspaceWindow.tsx#L102) `setDraft("")` 直接清空未发草稿；不支持粘贴图片、`@文件`、`/` 命令；托管会话不能多分屏并排看。
- **目标**：构建媲美 Alma + OpenMausBot + Cmux 的结构化时间线、原生协议交互卡、多模态 Composer 与多视图监控台。

#### 【架构与数据设计】
1. **SQLite 增量迁移（迁移键 `"d4_rich_chat_v1"`）**：
   - `chat_message` 表新增列：`kind TEXT NOT NULL DEFAULT 'text'`（取值：`text` | `thinking` | `tool` | `diff` | `question` | `plan` | `media` | `error`）、`meta_json TEXT`（存 tool 参数/输出/耗时/退出码/文件路径数组/图片附件路径）。
   - `managed_chat` 的 `approval` JSON 扩展 `kind` 字段：`command` | `file_change` | `question` | `plan` | `permissions` | `elicitation`，对应各自前端交互结构。
2. **协议响应动作扩展（`managed.rs`）**：
   - `managed::Action::AnswerQuestion { chat, token, answers: Value }`
   - `managed::Action::DecidePlan { chat, token, accept: bool, feedback: Option<String> }`
   - `managed::Action::AnswerElicitation { chat, token, action: String, content: Option<Value> }`
   - `managed::Action::GrantPermissions { chat, token, permissions: Value, scope: String }`
   - `managed::Action::Send` / `Post` 支持可选 `attachments: Vec<AttachmentInput>`（图片 base64 或本地文件引用）。

#### 【要怎么做】
1. **丰富后端事件采集与存储（`codex.rs`, `claude.rs`, `chats.rs`）**：
   - Claude Code：解析 `thinking` block 存为 `kind = "thinking"`；解析 `tool_use` 与 `tool_result` 配对更新同一 `key`，把工具名、精简入参、输出片段（上限 16KB，超长存临时文件可展开）、是否出错写入 `meta_json`；放开 `AskUserQuestion` 与 `ExitPlanMode`，将 `questions` 数组或 `plan` 原文打包进 `approval` JSON。
   - Codex App Server：解析 `item/commandExecution/outputDelta`（或完成输出）、`fileChange` 变更文件列表、`reasoning` delta 写入结构化 `chat_message`；将 `item/permissions/requestApproval` 与 `mcpServer/elicitation/request` 转为交互卡等待用户响应，不再自动拒绝。
2. **前端富渲染组件拆包（`apps/desktop/src/windows/workspace/chat/`）**：
   - 新建 `MarkdownContent.tsx`（引入轻量 Markdown 解析器如 `marked` + `DOMPurify` XSS 清洗 + 代码块高亮与一键复制 + 文件路径可点击跳转）。
   - 新建 `ToolCallCard.tsx`（折叠/展开命令输出、显示退出码、文件修改 badge、点击跳转 Diff 面板）。
   - 新建 `InteractionCard.tsx`（分别渲染：**命令/文件审批卡**、**Claude 多题问答卡**、**Plan 模式计划预览+打回反馈卡**、**Codex 权限/Elicitation 表单卡**）。
3. **升级 Composer（`WorkspaceComposer.tsx`）**：
   - 支持粘贴/拖拽图片（复用 `InspectorComposer.tsx` 的压缩与 7 天自动清理附件目录机制，存至 `<data_dir>/workspace-attachments/`）；对托管会话支持原生图片内容块注入，对外部群会话附带本地图片路径。
   - 输入 `@` 弹出当前项目/worktree 文件模糊列表（调用 D3 `Files::Search`）；输入 `/` 弹出工作台命令（`/review`, `/handoff`, `/worktree`, `/clear`）及 D7 的 Skills 列表。
   - 按 `room_id` / `chat_id` 持久化未发送草稿，切换房间/标签不丢文字和图片。
4. **多视图与快捷键（`ManagedGridView.tsx`, `KanbanView.tsx`, `CommandPalette.tsx`）**：
   - 主舞台标签升级为：`群聊` | `托管会话（支持单栏 / 2x1 / 2x2 分屏同屏盯盘）` | `任务看板` | `Diff 审查` | `媒体`。
   - **任务看板（`KanbanView.tsx`）**：按 `待派发(queued)` / `执行中(sent/waiting)` / `待处理(needs_input/approval/offline/uncertain)` / `已完成(completed)` 分列展示群任务卡与子任务进度。
   - **三态侧栏 + `Ctrl+K`**：左侧导航项目/房间/托管会话显示 Alma 风格实时状态点（运行中脉冲 / 等审批橙点 / 完成未读绿点）；按 `Ctrl+K` 打开全局命令与会话跳转面板。

#### 【参考项目源码指南】
- **`alma.now`**：参考其将 CLI 原始输出转换为结构化工具调用、Diff 摘要与子 Agent 折叠时间线的 UX 规范，以及三态侧栏信息层级。
- **`milind-soni/OpenMausBot`**：参考内联交互卡片（Shell/File/Question）如何在对话流与统一 Reducer 中流转，避免页面跳来跳去。
- **`BloopAI/vibe-kanban`**：参考看板列状态机与任务卡片密度设计。
- **`cmux`**：参考多 Agent 并发场景下的状态呼吸灯、未读通知角标与全键盘快速切换体验。

#### 【风险与避坑清单】
- **XSS 安全红线**：Agent 输出或文件内容包含不可信 HTML/SVG/Script，渲染 Markdown 时**必须**经过严格的 HTML 转义或 `DOMPurify` 白名单清洗，禁止 `dangerouslySetInnerHTML` 裸渲染未清洗内容，且 Tauri CSP 保持严格限制。
- **高频流式渲染卡顿**：长对话（350+ 条消息）若每次 `ChatDelta` 都重渲整棵 Markdown 树会掉帧，必须对历史已完成消息做 `React.memo` 隔离，仅当前正在流式的最后一条气泡增量重渲染。
- **file-size 限制**：前端新增视图必须拆进 `windows/workspace/chat/`、`windows/workspace/views/` 子目录，确保无任何文件超过 333 行。

#### 【验收标准与测试清单】
1. 协议验证：用模拟/真实 Claude Code 触发 `AskUserQuestion`（单选+多选）与 `ExitPlanMode`（先打回带修改意见，再批准执行），验证前端卡片完整渲染且响应后 CLI 正常继续。
2. 协议验证：用 Codex 触发 `item/permissions/requestApproval` 与结构化工具输出，验证前端展示 stdout 与变更文件列表。
3. 安全与性能验证：注入 `<script>alert(1)</script>` 与 `<img onerror=...>` 的 Markdown 文本不触发脚本执行；2x2 分屏同时跑 2 个流式会话时 UI 帧率流畅、`check:size` 通过。

---

### D5 · 多 Agent 编排引擎升级：共享黑板 + 竞速 Fan-out + 角色预设 + 可视化 DAG 与 Pipeline

#### 【做什么】目标与现状缺口
- **现状痛点**：
  1. 群里普通发言（`message` 表）只保存在前端展示，Agent 调用 MCP 工具完全读不到群聊背景和队友达成的共识。
  2. 一次只能 `@1 个成员` 派发单任务，无法“一题多派”同时让多个引擎/模型在不同 worktree 里背靠背竞速实现再对比择优。
  3. 缺少成员角色预设、不能改名/移除群成员、房间并发上限写死 `1..=4`、指挥官 Prompt 写死在 [worker.rs#L42-L47](../apps/desktop/src-tauri/src/workspace/worker.rs#L42-L47)。
  4. 父子任务关系在 [Coordination.tsx#L27-L44](../apps/desktop/src/windows/workspace/Coordination.tsx#L27-L44) 只有单层按钮列表，复杂多级任务缺少全局 DAG 视图与可复用 Pipeline。
- **目标**：构建兼具“共享上下文黑板 + 竞速对比 + 角色预设 + 可视化 DAG 流水线”的多 Agent 协同编排核心。

#### 【架构与数据设计】
1. **SQLite 增量迁移（迁移键 `"d5_orchestration_v1"`）**：
   - `room_note(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES room(id), key TEXT NOT NULL, title TEXT NOT NULL, content TEXT NOT NULL, author TEXT NOT NULL, updated_at INTEGER NOT NULL, UNIQUE(room, key))`
   - `role_preset(id TEXT PRIMARY KEY, name TEXT NOT NULL, engine_hint TEXT, system_prompt TEXT NOT NULL, sandbox_mode TEXT, allowed_tools_json TEXT, builtin INTEGER NOT NULL DEFAULT 0)`
   - `bot` 表新增列：`role_id TEXT REFERENCES role_preset(id)`、`archived INTEGER NOT NULL DEFAULT 0`。
   - `room_policy` 放宽 `parallel` 约束（迁移表重建或新建检查支持 `1..=16`），新增列 `commander_prompt TEXT`。
   - `fanout_group(id TEXT PRIMARY KEY, room TEXT NOT NULL, prompt TEXT NOT NULL, winner_task TEXT, created_at INTEGER NOT NULL)` + `fanout_item(group_id TEXT NOT NULL REFERENCES fanout_group(id), task_id TEXT NOT NULL REFERENCES task(id), worktree_path TEXT, PRIMARY KEY(group_id, task_id))`。
   - `workflow_template(id TEXT PRIMARY KEY, name TEXT NOT NULL, spec_json TEXT NOT NULL, builtin INTEGER NOT NULL DEFAULT 0)` + `workflow_run(id TEXT PRIMARY KEY, room TEXT NOT NULL, template_id TEXT NOT NULL, status TEXT NOT NULL, state_json TEXT NOT NULL, created_at INTEGER NOT NULL)`。
2. **新增工作台 MCP 工具（`workspace/toolset.rs`）**：
   - `workspace_read_room_context(task_id, limit)`：返回房间最近群消息、全部共享黑板笔记（`room_note`）、同房近期已完结任务摘要。
   - `workspace_update_note(task_id, key, title, content)`：创建或更新房间共享黑板（如 `architecture`, `api-contract`, `known-issues`），同步推送到前端黑板面板。

#### 【要怎么做】
1. **共享黑板与成员治理（`workspace/store/notes.rs`, 修改 `toolset.rs`, `coordination.rs`）**：
   - 开放成员管理 `Action`：`RenameBot`, `RemoveBot`（若有未完结任务则提示或先取消/归档 `archived=1` 保留历史引用完整性）、`SetBotRole`。
   - 支持编辑房间自定义 `commander_prompt`（若为空则沿用默认指挥官指令）与并发上限 `1..=16`。
   - 在右侧栏增加可折叠 **「群黑板 (Notes)」** 抽屉：人也可以直接编辑/置顶某条黑板约束，Agent 通过 `workspace_read_room_context` 随时对齐。
2. **竞速对比模式（Competitive Fan-out：`workspace/fanout.rs` + `FanoutComparePanel.tsx`）**：
   - 群聊输入支持多选成员或勾选“竞速模式（每个成员自动开独立 worktree）”。
   - 后端事务原子创建 `fanout_group`、为每个非同路径成员调用 `git_ops::create` 分配专属 branch/worktree、并发入队子任务（提示词注入各自工作目录提示）。
   - 所有竞速分支完成后，前端打开 **竞速对比视图**：并排展示各方案的 `git diff --stat`、通过的命令/测试结果、Token 与花费、摘要结论；用户点击 **“采纳此方案”** 后，自动将其合并/检出到目标分支（或设为后续主 worktree），并提示一键清理其余落选 worktree。
3. **角色预设与可视化 DAG 流水线（`workspace/workflow.rs` + `WorkflowView.tsx`）**：
   - 内置 5 个开箱即用角色预设（`Architect`, `Coder`, `Reviewer`, `QA Tester`, `Media Designer`），允许用户增删改自定义角色，并在创建托管会话或给外部成员设定角色时挂载。
   - 实现轻量 DAG 执行引擎（状态机驱动）：节点类型支持 `agent_task`（指派给指定角色/成员）、`parallel_group`（并行扇出）、`human_gate`（**人工审批闸门**，暂停等待人点“放行/修改后继续/中止”）、`media_draft`。每步前置节点输出自动作为后继节点上下文模板变量 `{{prev.summary}}` 注入。
   - 前端提供可视化节点树/流程图（纯 SVG/CSS Flex DAG 或轻量图渲染，清晰展示状态色、耗时与点击跳转对应任务卡）。

#### 【参考项目源码指南】
- **`makecindy/cindy`**：参考 Planner → Parallel Workers → Reviewer 角色分工与共享目标机制。
- **`EKKOLearnAI/ekko-studio`**：参考其 **Visual Executable Workflows + Human Approval Gates** 的节点流数据模型与人工闸门暂停/恢复机制。
- **`emdash` & `stravu/crystal`**：参考“同一需求派给多个异构 Agent 并行实现，然后横向比较 Diff 择优合并”的 Fan-out 对比体验。
- **`stablyai/orca`**：参考基于 CLI/工具的动态子任务扇出与 DAG 状态监督。
- **`alma.now`**：参考 Swarm 共享留言板协调模式与角色 Prompt 注入边界。

#### 【风险与避坑清单】
- **黑板并发写覆盖**：多个并发 Agent 同时更新同一个 `key` 的 `room_note` 时可能互相覆盖，应在 `workspace_update_note` 中支持可选乐观锁 `expected_updated_at` 或按成员归属分 `key` 命名空间，并保存最近修改者。
- **竞速模式成本爆炸**：多 Agent 同时跑同一大任务开销成倍上升，派发前应在 UI 显著提示参与成员数并受 D8 房间预算熔断限制。
- **DAG 死锁/环路**：工作流模板保存时必须运行拓扑排序校验无环，复用 `coordination.rs` 现有的递归 CTE 环路检测思路。

#### 【验收标准与测试清单】
1. Rust 单测：黑板工具权限校验（非同房间任务不可读写）；DAG 拓扑校验（含环模板被拒绝、Human Gate 正确阻塞后续节点直到批准）。
2. 隔离验证：用 2 个托管会话（分别绑不同 worktree）跑一次 Fan-out 竞速对比，查看横向 Diff 对比面板并成功采纳其中一个分支、清理另一个 worktree。
3. 隔离验证：跑通一条 `Planner -> [Human Gate] -> Coder` 预设工作流，验证人工闸门拦截与放行后自动把 Planner 摘要传给 Coder。

---

### D6 · 权限治理、统一收件箱与事件驱动自动化（Permission Broker + Triggers + Issue/IM 桥接）

#### 【做什么】目标与现状缺口
- **现状痛点**：
  1. 托管会话审批仅有“仅本次允许 / 拒绝”，缺少“本会话放行同类 / 项目规则放行”、危险命令高亮和拒绝原因回传。
  2. [AttentionPanel](../apps/desktop/src/windows/workspace/Coordination.tsx#L46-L62) 与 [store.attention()](../apps/desktop/src-tauri/src/workspace/store/coordination.rs#L225-L243) 只聚合了群任务与 Codex 原生等待，托管会话自身卡在 `approval`、其他客户端的审批、以及待确认计费的媒体草稿均未进入 Inbox，且不能在 Inbox 内直接点击处理。
  3. 工作台完全依赖人手工输入触发，不支持定时任务、Webhook、GitHub Issue/PR 联动和 IM（飞书/Slack 等）远程审批通知。
- **目标**：建立分层安全审批治理中心、实现单屏清零的统一 Inbox，并开放安全受控的定时/工单/IM 触发能力。

#### 【架构与数据设计】
1. **SQLite 增量迁移（迁移键 `"d6_governance_automation_v1"`）**：
   - `workspace_allow_rule(id TEXT PRIMARY KEY, scope TEXT NOT NULL, project TEXT, chat TEXT, pattern TEXT NOT NULL, action TEXT NOT NULL DEFAULT 'allow', created_at INTEGER NOT NULL)`
   - `trigger_rule(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES room(id), kind TEXT NOT NULL, name TEXT NOT NULL, spec_json TEXT NOT NULL, target_bot TEXT, prompt_template TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, last_run_at INTEGER, next_run_at INTEGER)`
   - `trigger_run(id TEXT PRIMARY KEY, rule_id TEXT NOT NULL REFERENCES trigger_rule(id), status TEXT NOT NULL, task_id TEXT, detail TEXT, at INTEGER NOT NULL)`
   - `im_bridge_config`（仅存非密钥配置如 Webhook URL 脱敏标识、事件订阅开关；密钥全存 Windows Credential Manager）。
2. **统一 Inbox 项模型**：
   - 返回项新增 `kind`: `"task_attention"` | `"managed_approval"` | `"client_approval"` | `"media_draft"` | `"workflow_gate"`，附带 `actions: Vec<InboxQuickAction>` 供前端原位渲染按钮。

#### 【要怎么做】
1. **Permission Broker 与高危拦截（`workspace/permissions.rs`）**：
   - 复用/对齐主程序 `crates/hud-core/src/state/approval_resolution.rs` 的命令匹配模型（前缀/正则匹配工具名与命令），在托管会话 `can_use_tool` / `requestApproval` 到达时：
     - 先跑 **高危规则检测**（如 `rm -rf`, `Remove-Item -Recurse -Force`, `git push --force`, `curl|iex`, 访问 `.ssh`/凭据文件），命中则标记 `high_risk: true`（强制弹窗红标预警，**永不自动放行**）。
     - 未命中高危且匹配用户配置的项目/会话 `workspace_allow_rule` 时自动放行并记入审计消息；否则向前端推送扩展审批卡，支持 **「允许本次」/「本会话允许此类」/「本项目永久放行」/「拒绝（可填原因）」**。
2. **统一「待你处理」原位决策（改造 `store/coordination.rs`, `AttentionPanel.tsx`）**：
   - `store.attention()` 联合查询：`task` 异常/提问 + `managed_chat(status='approval')` + `media_job(state='draft')` + `workflow_run(status='waiting_gate')` + `McpHost` 中全客户端的待审批会话。
   - 新增 `Action::ResolveAttention { kind, id, decision, payload }`，支持直接在 Inbox 卡片点允许/拒绝、填答案、确认生图扣费、放行工作流闸门。
3. **定时任务与本地 Webhook（`workspace/triggers.rs`）**：
   - 引入轻量 Cron 解析（如纯 Rust cron crate 或自实现标准 5 段 cron 计算），后台 tokio scheduler 每分钟检查到期 `trigger_rule`。
   - 可选绑定本机 loopback Webhook（带 Bearer Token 校验，Token 存 Credential Manager），接收外部事件后按模板向指定房间派发任务。
   - **安全默认原则**：自动化触发的任务默认运行在 `read-only` 沙箱或开启强制审批模式，避免无人值守自动改坏代码或无限烧费。
4. **GitHub Issues/PRs 联动 & IM 通知桥接（`workspace/integrations/github.rs`, `im.rs`）**：
   - **GitHub 面板**：优先检测本机 `gh` CLI（`gh issue list --json ...`, `gh pr list --json ...`），零额外配置即可在工作台侧边查看 Issue/PR，点 **“用新 Worktree 处理此 Issue”** 自动建分支并把正文/评论喂给指挥官或托管会话。
   - **IM 通知桥接**：当 Inbox 新增 `high_risk`、`needs_input`、`approval`、`failed` 或 `completed` 时，按用户配置向飞书自定义机器人 / Slack / Telegram 推送卡片（飞书/Slack 支持回调签名校验），支持在手机 IM 回复快速指令触发审批或追问。

#### 【参考项目源码指南】
- **`milind-soni/OpenMausBot`**：重点参考其 **Permission Broker** 拦截放行架构、**Scheduler / Webhook / App Events** 三位一体触发器设计，以及敏感凭据加密隔离实践。
- **`stablyai/orca`**：参考 GitHub PR / Linear / Jira 工单面板如何一键派生 Worktree 并灌入上下文。
- **`makecindy/cindy`**：参考飞书（Lark）与 Slack 双向通知/交互集成模式。

#### 【风险与避坑清单】
- **自动化死循环与费用失控**：Webhook/Cron 触发器必须配备 **防抖冷却时间（Cooldown）** 和 **单日最大触发次数**，且触发出的任务禁止自动触发自身 Webhook，防止无限递归烧光 API 额度。
- **规则匹配过宽导致误放行**：项目级永久放行规则不得匹配裸命令 `bash` / `powershell` / `cmd`，必须细化到具体子命令前缀（如 `cargo test`、`pnpm lint`）并禁止含管道/分号链注入。
- **Webhook 安全**：默认仅监听 `127.0.0.1`，若对外开放必须走 D9 的 TLS/Token 鉴权。

#### 【验收标准与测试清单】
1. Rust 单测：高危命令检测器拦截 `rm -rf /`、`git push --force`、`Invoke-WebRequest ... | iex`；白名单规则正确匹配 `cargo test` 但拒绝 `cargo test && rm -rf`。
2. Rust 单测：Cron 下一次触发时间计算准确；触发器并发冷却防重入有效。
3. 隔离验证：在统一 Inbox 中连续原位完成 1 次托管会话审批、1 次媒体草稿确认、1 次群任务失败确认，无需跳转各自子标签页。

---

### D7 · 项目持久记忆（Memory）与可复用技能中心（Skills）

#### 【做什么】目标与现状缺口
- **现状痛点**：每次在工作台开新托管会话、切工作树或换引擎，Agent 都要重新摸索项目目录、测试命令、代码红线与历史踩坑，工作台未沉淀任何项目级工程记忆与技能资产。
- **目标**：打造“文件透明可读 + SQLite 快速检索 + 跨引擎自动注入 + 人工审核防污染”的项目记忆与 Skills 管理中心。

#### 【架构与数据设计】
1. **双层存储设计（File-First + SQLite Index）**：
   - 文件层（项目可选两种存放位置：共享模式 `<project_root>/.agent-hud/memory/` 可随 Git 提交给团队，或私有模式 `<data_dir>/project-memory/<project_id>/`）：
     - `core.md`：项目核心规范、构建/测试命令、红线约束（限制建议 ≤ 4KB，启动自动注入）。
     - `topics/<slug>.md`：按专题拆分的架构笔记、排错经验（按需检索读取）。
   - SQLite 索引（迁移键 `"d7_memory_skills_v1"`）：
     - `memory_proposal(id TEXT PRIMARY KEY, project TEXT NOT NULL, target_file TEXT NOT NULL, title TEXT NOT NULL, diff_or_content TEXT NOT NULL, author_bot TEXT, status TEXT NOT NULL DEFAULT 'pending', created_at INTEGER NOT NULL)`
     - `project_skill_pref(project TEXT NOT NULL, skill_id TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, PRIMARY KEY(project, skill_id))`
2. **新增工作台 MCP 工具（`workspace/toolset.rs`）**：
   - `workspace_memory_search(task_id, query)`：检索项目记忆标题与匹配段落。
   - `workspace_memory_read(task_id, path)`：读取指定记忆文件（限制在记忆目录内）。
   - `workspace_memory_propose(task_id, file, title, content)`：Agent 提议新增或更新记忆（根据项目设置进入人工审核 `pending` 或直接追加）。

#### 【要怎么做】
1. **项目记忆引擎（`workspace/memory.rs` + `MemoryPanel.tsx`）**：
   - 读写 `core.md` 与 `topics/*.md`（严格校验文件名 slug，禁止路径穿越）。
   - 每次创建或启动托管会话首轮、或派发群任务时，若 `core.md` 非空且开启自动注入，将精简摘要附在系统上下文中（注明来源文件以便 Agent 核实）。
   - 前端提供记忆编辑器、主题列表、以及 **「Agent 记忆提议审核队列」**（支持对比变更后一键批准写入或丢弃）。
2. **Skills 发现与管理中心（`workspace/skills.rs` + `SkillsPanel.tsx`）**：
   - 自动扫描项目 `<root>/.agents/skills/*/SKILL.md`、`<root>/.claude/skills/*/SKILL.md` 与用户全局 `%USERPROFILE%/.agents/skills/` / `~/.claude/skills/`，解析 YAML frontmatter（`name`, `description`）。
   - 在工作台提供 Skills 面板：搜索、查看 `SKILL.md` 详情、配置当前项目启用的 Skill 集合。
   - 与 D4 Composer 联动：输入 `/<skill-name>` 时自动附带提示词指引或展开 Skill 上下文注入给目标成员。
3. **成功任务一键提炼为 Skill（`Action::DistillSkill`）**：
   - 在已完成（`completed`）的任务卡或托管会话菜单上增加 **「提炼为 Skill」** 按钮：将本次任务目标、关键执行步骤与踩坑总结发给会话/轻量生成器，产出一份符合规范的 `SKILL.md` 草案弹窗供用户编辑并保存到 `.agents/skills/<name>/SKILL.md`。

#### 【参考项目源码指南】
- **`makecindy/cindy`**：参考跨引擎共享持久记忆（在一个 Harness 中纠错，自动生效到所有其他 Harness）。
- **`EKKOLearnAI/ekko-studio`**：参考按 Profile/项目组织记忆文档与 Skill Bundles 管理界面，以及技能-记忆关联视图设计。
- **`multica-ai/multica`**：参考将每次成功任务沉淀为团队可复用 `SKILL.md` 的工作流闭环设计。

#### 【风险与避坑清单】
- **记忆幻觉与投毒风险**：Agent 经常把一次性临时现象写成“永久规范”，因此默认必须开启 **“写记忆需人工确认（Propose-and-Approve）”**，并限制 `core.md` 注入长度（如上限 4000 字符）防止撑爆各引擎上下文窗口。
- **Git 仓库洁癖冲突**：部分团队不希望在仓库里多出 `.agent-hud/` 目录，必须提供开关让用户选择“存本项目 `.agent-hud/`（团队共享）”还是“存本机 Agent HUD 数据目录（个人私有）”。

#### 【验收标准与测试清单】
1. Rust 单测：记忆文件名/路径校验拦截 `../`；frontmatter 解析器正确兼容引号、多行 description 与缺失字段；`core.md` 截断逻辑不破坏 UTF-8 字符边界。
2. 隔离验证：在项目 A 的 Codex 托管会话中执行 `workspace_memory_propose`，在工作台批准写入 `core.md` 后，新开 Claude Code 托管会话验证其自动读到了该规范；测试 `/skill` 在输入框补全并发送。

---

### D8 · 深度打通 Agent HUD 自有王牌资产（Ledger 成本 + 账号额度联动 + 浏览器扩展拾取 + HUD 悬浮联动）

#### 【做什么】目标与现状缺口
- **现状痛点**：
  1. 主程序拥有完整的 `crates/hud-core/src/ledger/`（精确 Token/Cache 定价、中转站倍率、按会话查询）与 `account_monitor`（多账号 5h/7d 额度实时监控），但工作台任务卡与托管会话完全不显示 Token 和费用，也不感知账号额度告警。
  2. [apps/browser-extension/](../apps/browser-extension/manifest.json) 与 [inspector.rs](../apps/desktop/src-tauri/src/inspector.rs) 已经能拾取网页元素 DOM + 源码位置 + 标注截图，但目前只发给侧边栏 Drawer 里的 `InspectorComposer`，无法直接发送到工作台群聊或托管会话。
  3. 工作台的托管会话与群任务互派情况未完整同步到主 HUD 灵动岛/侧边条，用户在 HUD 悬停面板上也无法直接审批托管会话。
- **目标**：将主程序的 4 大独有优势能力无缝注入工作台，形成竞品极难短期复制的体验护城河。

#### 【架构与数据设计】
1. **SQLite 增量迁移（迁移键 `"d8_hud_synergy_v1"`）**：
   - `room_policy` 新增列：`daily_budget_usd REAL`、`task_budget_usd REAL`。
   - `task` 表新增列：`tokens_in INTEGER`、`tokens_out INTEGER`、`tokens_cache INTEGER`、`cost_usd REAL`（缓存从 Ledger 汇总来的快照，避免频繁重扫账本）。
2. **跨模块桥接接口**：
   - `workspace/budget.rs`：持有 `HudStateManager` 引用，封装 `session_cost(agent, native_session_id)` 与 `room_spend_today(room)`。
   - 扩展 [inspector.rs](../apps/desktop/src-tauri/src/inspector.rs)：支持 `CaptureTarget = "drawer" | "workspace"`，新增事件 `workspace://inspector-draft` 与 Tauri 命令 `workspace_take_inspector_draft`。

#### 【要怎么做】
1. **打通 Ledger 实时成本与预算熔断（`workspace/budget.rs`）**：
   - 参考 [commands/ledger.rs](../apps/desktop/src-tauri/src/commands/ledger.rs) 调用 `manager.ledger_session_detail(agent, &native_id)`：
     - 在每个托管会话顶栏和每张群任务卡底部显示：`Token 用量（含缓存命中率）+ 预估费用（USD / 人民币换算）`。
     - 当配置了 `room_policy.daily_budget_usd` 或 `task_budget_usd` 且达到 100% 时：自动将房间设为 `paused = 1`，写入一条高优通知到统一 Inbox 提示“已触发预算熔断”，防止无人值守持续烧钱。
2. **账号额度联动感知与指挥官调度提示**：
   - 读取 `manager.snapshot().accounts` 与配置中的 `glow_warn_pct`：
     - 当某引擎绑定的当前账号额度接近预警线（如 5h 已用 ≥ 85%）时，在工作台顶栏与对应成员卡片旁显示黄色/红色配额徽章。
     - 扩展 `workspace_list_bots` MCP 返回结构，附带成员引擎的 `quotaStatus`（`ok | warning | exhausted`）及剩余窗口重置倒计时，提示指挥官优先把新任务派给额度充裕的引擎/成员。
3. **浏览器扩展拾取直通工作台（修改 `inspector.rs` + `apps/browser-extension/options.*`）**：
   - 在浏览器扩展设置页与拾取浮层中增加目标选择：**发送到「HUD 抽屉」或「项目工作台当前会话」**（默认若 `hud-workspace` 窗口聚焦则可一键直发工作台）。
   - `inspector.rs` 收到发往工作台的捕获数据时，自动保存截图到私有附件目录并发射 `workspace://inspector-draft` 事件给 `hud-workspace` 窗口将其拉至前台，直接把 DOM 信息、源码文件行号与截图填入当前群聊或托管会话输入框。
4. **HUD 悬浮条 / 灵动岛与工作台双向同步**：
   - 在 `crates/hud-core` 或 `workspace` 桥接层把活跃的 `managed_chat` 映射为实时 `SessionView`（带明确标签与工作台跳转 ID），使 HUD 灵动岛、侧边条与统计面板也能统计并展示工作台发起的托管对话。
   - 主 HUD 审批卡点击放行/拒绝托管会话时，直接路由调用工作台 `managed.command(Approval)`；点击 HUD 中工作台所属会话/飞线动画，直接调用 `open_workspace_window(task)` 聚焦对应任务卡或托管标签页。

#### 【参考项目源码指南】
- **本仓库自有成熟模块（核心复用）**：
  - [crates/hud-core/src/ledger/](../crates/hud-core/src/ledger/analytics.rs) 与 [commands/ledger.rs](../apps/desktop/src-tauri/src/commands/ledger.rs)：直接复用账本会话级详情与货币换算。
  - [crates/hud-core/src/account_monitor/](../crates/hud-core/src/account_monitor/metrics.rs)：复用多账号配额窗口读取。
  - [apps/desktop/src-tauri/src/inspector.rs](../apps/desktop/src-tauri/src/inspector.rs) 与 [apps/browser-extension/](../apps/browser-extension/pick.js)：复用 DOM + 源码位置 + 截图拾取管线。
- **外部参考**：
  - **`stablyai/orca`**：参考其账户/额度监控与切换、以及 UI 元素拾取截图直接注入 Agent 上下文的产品闭环。
  - **`BloopAI/vibe-kanban`**：参考浏览器预览检查器如何辅助前端功能自验。

#### 【风险与避坑清单】
- **外部客户端与托管会话账本归因口径不一致**：部分外部客户端（如 Cursor/TRAE）未暴露精确单会话本地日志或只按账户统计，UI 需明确区分“精确会话账本”与“暂无法统计（显示 `—`）”，严禁伪造或均摊估算数字。
- **预算熔断延迟**：Ledger 文件扫描存在 1–3 秒异步延迟，熔断应作为“防失控安全网”在任务结束/派发新任务前校验，并在 UI 说明可能存在单回合尾部溢出。
- **主程序与工作台双向同步环路**：将托管会话注入 HUD `SessionView` 时，切勿反过来又被 `Candidates` 识别成“外部会话”允许重复邀请，必须通过 `managed:<id>` 前缀或 `SessionSource` 严格过滤。

#### 【验收标准与测试清单】
1. Rust 单测：模拟账户额度超 `glow_warn_pct` 时 `workspace_list_bots` 返回正确的 `quotaStatus`；模拟房间累计花费超过 `daily_budget_usd` 后 `store.claim()` 拒绝继续派发新任务并自动暂停房间。
2. 联调验证：在 Chrome 加载 `apps/browser-extension`，用扩展拾取本地页面元素并选择发送到工作台，验证 `hud-workspace` 输入框自动填好源码位置与截图附件。
3. 联调验证：在工作台运行托管会话，在桌面 HUD 悬浮条/抽屉面板看到该会话状态，点击跳转回工作台精准定位。

---

### D9 · 跨端远程操控与多机协同：激活 LAN 模块 + 移动 Web/PWA + SSH 远端工作区 + 可选 E2EE 中继

#### 【做什么】目标与现状缺口
- **现状痛点**：
  1. [crates/hud-core/src/lan/mod.rs](../crates/hud-core/src/lan/mod.rs#L1-L2) 已实现一次性配对令牌、SHA-256 哈希、证书指纹绑定、设备吊销与增量序号，但明确注释 `The HTTPS listener from the upstream LAN spec is not started here`（尚未启服务）。
  2. 工作台目前仅能在本地桌面 Tauri 窗口中操作，离开电脑无法审批、看进度、追问或中止失控 Agent，也无法在本地工作台纳管远端 Linux/GPU 服务器上的代码库。
- **目标**：激活安全的局域网/Tailscale Web 与 WebSocket 网关并配套移动优先控制台，同时分阶段扩展 SSH 远端项目节点与零知识 E2EE 中继。

#### 【架构与数据设计】
1. **分三小步演进（避免单次过大）**：
   - **D9.1 本地 HTTPS + WSS 网关 & 移动 Web/PWA 控制台**（优先落地）
   - **D9.2 SSH 远端工作区节点**（中期）
   - **D9.3 可选 E2EE 中继**（远期）
2. **复用现有依赖与模块**：
   - Workspace [Cargo.toml](../Cargo.toml#L26-L32) 已引入 `ring`（加密/TLS 指纹）与 `tungstenite`（WebSocket），[crates/hud-core/src/lan/](../crates/hud-core/src/lan/mod.rs) 已具备完整配对状态机，[RemoteLanPanes.tsx](../apps/desktop/src/windows/settings/RemoteLanPanes.tsx) 已有设置页框架。
3. **SQLite 增量迁移（迁移键 `"d9_remote_v1"`）**：
   - `project` 表新增列：`host_id TEXT NOT NULL DEFAULT 'local'`。
   - `remote_host(id TEXT PRIMARY KEY, name TEXT NOT NULL, ssh_target TEXT NOT NULL, port INTEGER NOT NULL DEFAULT 22, auth_mode TEXT NOT NULL, status TEXT NOT NULL, last_seen_at INTEGER)`。

#### 【要怎么做】
1. **D9.1 激活安全 HTTPS + WSS 网关（`workspace/remote/server.rs`, 联动 `crates/hud-core/src/lan/`）**：
   - 使用 `ring` 生成本地自签名证书（持久化在私有目录），暴露基于 `lan::Hub` 一次性扫码令牌配对接口（生成二维码供手机扫描，5 分钟过期，仅限一次使用）。
   - 所有后续 HTTP REST 与 WSS 连接强制校验 `Authorization: Bearer <client_token>` 及 TLS 证书指纹；支持在设置页一键查看已配对设备与吊销。
   - 将 D1 的 `EventSink` 接到 WSS 广播流，并向已授权客户端暴露安全子集操作：`GetSnapshot`, `ResolveAttention`（审批/问答/确认生图）, `SendToChat`, `StopChat`, `GetDiffSummary`。
2. **D9.1 移动适配 Web/PWA 控制台（`apps/desktop/src/windows/remote/`）**：
   - Vite 多入口或复用路由打包出一份极轻的移动端响应式界面，直接由本地网关静态托管。
   - 重点优化手机竖屏高频动作：**待你处理红标审批队列**、**流式对话查看**、**一键 Stop**、**浏览器 Web Speech API / 系统听写语音输入追问**、**精简 Diff 变更查看**。
3. **D9.2 SSH 远端项目节点（`workspace/remote/ssh.rs`）**：
   - 允许在工作台添加 SSH 主机（如 `dev@gpu-box`），通过本机 OpenSSH ControlMaster 复用通道执行远端 `git` 查询、Worktree 管理、文件读取，并通过 SSH stdio 隧道或远端轻量 `agent-hud-agent` 进程托管运行远端服务器上的 Claude/Codex。
4. **D9.3 可选零知识 E2EE 中继（`workspace/remote/relay.rs`）**：
   - 面向无 Tailscale/公网 IP 场景，客户端与手机端通过扫码交换 X25519 公钥协商对称密钥，所有通过可选中继服务转发的消息与 Diff 均在端侧用 AES-256-GCM（`ring::aead`）加密，中继服务器盲转密文。

#### 【参考项目源码指南】
- **`pingdotgg/t3code`**：参考 `apps/server` 如何同时服务桌面 Electron 与移动端/Web 瘦客户端，以及结合 Tailscale 组网的极简远程架构。
- **`getpaseo/paseo`**：参考桌面/Web/移动端共享同一守护进程协议、语音输入体验与 E2EE 中继设计。
- **`slopus/happy`（`happy-server`）**：重点参考 **零知识端到端加密（E2EE）同步协议** 与离线推送通知设计。
- **`stablyai/orca`**：参考 SSH 远程主机挂载 worktree 与远端终端代理实现。
- **`EKKOLearnAI/ekko-studio`**：参考 LAN / 直连 / 云中继多网络拓扑自动回退连接器。

#### 【风险与避坑清单】
- **Windows 防火墙与端口暴露风险**：默认网关开关**必须默认关闭**，开启时默认仅绑定 loopback 或用户显式选择的局域网接口；绝不允许无鉴权暴露 `0.0.0.0`，防止同网段恶意请求调用本地工具执行任意代码。
- **高危审批的远程边界**：可提供安全选项“移动端默认允许查看与普通追问，高危命令（D6 `high_risk`）可配置是否允许远程放行”，由用户自主把控风险。
- **静态资源防路径穿越**：托管 Web/PWA 静态资源必须全部内嵌编译进二进制（如 `include_dir`）或严格做规范化路径白名单校验，禁止读任意磁盘文件。

#### 【验收标准与测试清单】
1. Rust 单测：配对码过期拒绝、重复使用拒绝、吊销后原 Bearer Token 立即返回 `401 Unauthorized`、未带指纹/Token 的 WebSocket 握手被拒绝。
2. 实机双端验收：按任务书约定在同网段第二台设备（或手机浏览器通过局域网/Tailscale）扫码配对后，实时看到工作台流式输出，完成一次工具审批与一次 `Stop` 中断，最后吊销该设备验证立即断连。

---

### D10 · 多模态「生图与生视频」升级为创意与工程协同流水线

#### 【做什么】目标与现状缺口
- **现状痛点**：
  1. [workspace/media/provider.rs](../apps/desktop/src-tauri/src/workspace/media/provider.rs#L54-L58) 写死 `gemini-nano-banana-3`（1K PNG）和 `gemini-omni-1.2-flash`（720p/5s MP4），无法切换其他模型/供应商/分辨率/时长/一次出多张。
  2. [MediaPanel.tsx](../apps/desktop/src/windows/workspace/MediaPanel.tsx#L93-L96) 只允许选本项目刚生成的图片作视频首帧，不能从本地电脑/项目目录/剪贴板上传任意参考图。
  3. MP4 只能通过 `ShellExecuteW` 唤起系统播放器（[media.rs#L103-L122](../apps/desktop/src-tauri/src/workspace/media.rs#L103-L122)），无法在工作台内直接播放与画廊对比；且生成的资产停留在 `workspace-media` 数据目录中，没有一键写入项目源码目录并回传前端 Agent 的工程闭环。
- **目标**：保留“人类确认计费 + 每日配额上限 + Key 仅存凭据管理器”的优秀安全护栏，把媒体能力扩展为真正可参与软件工程交付的多模态生产力模块。

#### 【架构与数据设计】
1. **SQLite 增量迁移（迁移键 `"d10_media_pipeline_v1"`）**：
   - `media_job` 表新增列：`provider TEXT NOT NULL DEFAULT 'gemini'`、`model TEXT`、`params_json TEXT`（分辨率/时长/数量/seed）、`source_path TEXT`（本地外部参考图安全副本路径）、`batch_id TEXT`（支持一次生 1–4 张同批对比）、`exported_path TEXT`（导出到项目目录后的相对路径）。
2. **拆分子模块（严格遵守 ≤333 行）**：
   - 后端：`workspace/media/provider/mod.rs`（`MediaProvider` trait）、`gemini.rs`、`openai_compat.rs`（支持 OpenAI Images / 兼容 `/v1/images/generations` 中转站）、`local_ref.rs`（本地参考图导入与魔数/尺寸安全校验）。
   - 前端：`windows/workspace/media/MediaCompose.tsx`、`MediaGallery.tsx`、`MediaSettingsModal.tsx`（精简 `MediaPanel.tsx`）。
3. **新增工作台动作与 MCP 工具**：
   - `media::Action::ImportReference { room, data_base64 | file_path }`
   - `media::Action::StreamAsset { job }`（或注册安全 Tauri 协议 / 分段读取供 HTML5 `<video>` 内嵌播放）
   - `media::Action::ExportToProject { job, relative_path, target_bot: Option<String> }`（将已定稿产物安全复制到当前项目指定路径如 `public/assets/hero.png`，可选同时向指定编码 Agent 发一条附带相对路径和宽高信息的消息）。
   - `toolset.rs` 新增 `workspace_export_media(task_id, job_id, relative_path)`（先校验 `job.state == "completed"` 且目标路径在项目根/当前 worktree 边界内、不含 `..` 且不覆盖 `.git`）。

#### 【要怎么做】
1. **多供应商 & 可配参数改造（`workspace/media/provider/`）**：
   - 定义 `MediaProvider` trait（`submit`, `poll`, `download`），保留 Gemini Interactions 实现，扩展 OpenAI 兼容图片生成接口（复用用户熟悉的 Key 管理模式存 Windows Credential Manager，Target 区分 `Agent HUD/Workspace Media/<provider>`）。
   - 允许在生成表单选择：供应商/模型、图片分辨率（`1K`/`2K`）与出图数（`1..=4` 张）、视频时长（`5s`/`8s`/`10s`）与分辨率。依然严格执行：**任何 Agent 提议或用户草稿必须显式点「开始生成 · 可能计费」且通过每日配额闸门后才发起真实请求**。
2. **本地任意参考图与内嵌画廊/视频播放（`MediaGallery.tsx`, `MediaCompose.tsx`）**：
   - 支持粘贴截图、拖拽文件或文件选择器导入参考图（校验 PNG/JPEG/WEBP 魔数与大小 ≤ 8MB 后拷贝一份到 `workspace-media/refs/`）。
   - 前端将线性任务列表升级为 **网格画廊 + 版本对比视图**，支持在工作台卡片内直接通过 `<video controls>` 播放已完成的 MP4，以及一键复制 Prompt 再微调生成。
3. **媒体资产入库项目 & 前端 Agent 联动闭环**：
   - 在已完成的图片/视频卡片上增加 **「导出到项目」** 按钮：弹出路径输入（默认记住项目上次导出目录如 `src/assets/` 或 `public/images/`）和“同时通知成员”下拉框；后端使用原子写校验目录逃逸后落盘，若选了编码成员则自动在群聊中派发或提示路径与分辨率。
   - 让“生图/视频专员”与“前端编码 Agent”在同一个群里由指挥官编排：`前端 Agent 提议所需图标/插画(workspace_draft_media) → 人在画廊挑图确认并定稿 → 导出到项目路径 → 前端 Agent 自动引用进组件并用 D8 浏览器扩展截图自验`。

#### 【参考项目源码指南】
- **本仓库已有优秀基底**：[workspace/media.rs](../apps/desktop/src-tauri/src/workspace/media.rs)（状态机：`draft -> queued -> submitting -> remote -> completed/uncertain/failed`、魔数校验、原子 `NamedTempFile` 替换）与 [workspace/media/key_windows.rs](../apps/desktop/src-tauri/src/workspace/media/key_windows.rs)（Credential Manager 安全存取）。
- **`alma.now`**：参考其富媒体资产卡片在对话流中的内嵌呈现与点击即打开体验。
- **`EKKOLearnAI/ekko-studio`**：参考其对图片/视频/文档等多模态工作区产物的统一画廊式预览与在 Agent 对话间流转的方式。

#### 【风险与避坑清单】
- **大视频文件内嵌播放内存爆炸**：绝对禁止像图片那样把几十 MB 的 MP4 转成整段 `data:video/mp4;base64,...` 塞进 JSON IPC 返回给前端！必须通过 Tauri 自定义资产协议或本地受 Token 鉴权的 HTTP Range 流式端点（支持 `206 Partial Content`）给 `<video src="...">` 播放。
- **任意文件覆盖风险**：`ExportToProject` 必须严格规范化路径，禁止写入 `.git/`、`.env`、或项目根目录之外的任何位置；若目标文件已存在，默认要求明确勾选覆盖或自动重命名。
- **多供应商 Key 隔离**：新增供应商 Key 必须全部走 Windows Credential Manager，绝不写入 `workspace.sqlite` 或普通 `config.json`。

#### 【验收标准与测试清单】
1. Rust 单测：参考图上传拦截伪造后缀的无效二进制；`ExportToProject` 拦截 `../outside.png` 与 `.git/hooks/pre-commit`；多供应商配额计数按自然日正确累加与拦截。
2. 隔离验证：本地导入一张参考图生成图片/视频草稿 → 在统一 Inbox 或画廊确认 → 验证 `<video>` 标签原位可拖动进度条播放（Range 流正常）→ 一键导出到测试项目 `public/assets/` 并验证编码成员收到准确相对路径。

---

## 3. 分阶段集成排期建议

> **当前执行提示（针对 `feat/ws-10d-upgrade` 分支）**：**Wave 1（`c9da681`）**、**Wave 2 + Wave 2.5（`251b462`, `19b2c44`）**、**Wave 3（`267e494`）** 与 **Wave 4（`a8e2550`）** 已全部通过验收并合入 `main`，10 个升级维度（D1–D10）全部完成闭环。

| 阶段 | 包含工作包 | 交付里程碑 |
| :--- | :--- | :--- |
| **Phase 1（P0 止痛与复用）** | **D1** + **D2** + **D8(成本/扩展/HUD)** + **D4(富渲染与协议卡)** | 彻底告别轮询与每回合冷启动；全客户端入群互派；托管会话完整交互（问答/计划/Steer）；浏览器拾取直通工作台；任务与会话显示实时成本。 |
| **Phase 2（P1 代码交付闭环）** | **D3** + **D4(多分屏与看板)** + **D6(统一 Inbox 原位决策)** | Worktree 全生命周期与 `.env` 初始化；Per-Turn Checkpoint 时光机；行内 Diff 批注回流与一键 PR；内嵌 ConPTY 终端；统一 Inbox 单屏清零阻塞。 |
| **Phase 3（P2 编排与资产护城河）** | **D5** + **D6(规则/定时/Issue/IM)** + **D7** + **D10** | 共享黑板 + 竞速 Fan-out 对比 + 可视化 DAG；项目持久化 Memory 与 Skills 中心；GitHub Issue/PR 与 IM 联动；多模态创意资产直接导出进项目。 |
| **Phase 4（P3 跨端与远控生态）** | **D9** | 激活 `hud-core/lan` 安全网关与移动 Web/PWA 控制台；SSH 远端工作区与可选零知识 E2EE 中继。 |

---

## 4. 附录：标杆开源项目速查表（供执行 Agent 查阅）

| 项目名称 | 仓库 / 入口 | 核心技术栈 | 最值得深入阅读与借鉴的设计点 |
| :--- | :--- | :--- | :--- |
| **Cindy** | `makecindy/cindy` | TypeScript, Rust, Swift | Multi-Harness Continuity（跨引擎上下文无损切换）、跨会话共享记忆与技能、Planner/Workers/Reviewer 角色协作、Slack/飞书集成。 |
| **T3 Code** | `pingdotgg/t3code` | TypeScript (`apps/server`, `packages/contracts`, Electron, Mobile) | Event-Sourced 控制面、隐藏 Git Ref 的 Per-Turn Checkpoint 与回滚、Unified/Split Diff + 一键 Commit/Push/PR、ACP 协议接入、Tailscale 远程同步。 |
| **Orca** | `stablyai/orca` | Electron, React, TypeScript, Monaco, `xterm.js`/`node-pty` | Diff 行内评论回流、Worktree 级内嵌浏览器 + CDP 元素拾取闭环、Agent 可编程控制工作台 CLI、Linear/Jira/GitHub PR 联动、SSH/VM 远程运行。 |
| **Paseo** | `getpaseo/paseo` | TypeScript (`packages/server`, `@getpaseo/client`, Expo/Electron) | 守护进程侧插件向多端投影 UI、单窗全功能分屏、移动端语音控制、零登录 E2EE 中继。 |
| **Ekko Studio** | `EKKOLearnAI/ekko-studio` | TypeScript (Vue 3, Pinia, Koa, Socket.IO, SQLite) | 可视化可执行工作流 + 人工审批闸门、多引擎独立边界群聊、Skill Bundles 与 Journey Graph、全格式文件内嵌预览、iOS 灵动岛进度追踪。 |
| **Alma + Herdr** | `alma.now` / `herdr` / `herdr-core` | Rust (`herdr` 终端复用器) + 原生跨平台客户端 | Rust 无头后台会话保活（关窗不断连）、Raw Terminal ↔ 结构化时间线双向映射、三态高信噪比侧栏分拣、Lead/Swarm 协作。 |
| **OpenMausBot** | `milind-soni/OpenMausBot` | Electron, React, SSE Event Bus, Composio, `cua-driver` | 单一 SSE 事件总线 + 前端 Reducer、Driver Registry 故障降级、Permission Broker、Cron/Webhook/App Events 触发器、多账号隔离凭据管理。 |
| **Vibe Kanban** | `BloopAI/vibe-kanban` | Web/App + Git Worktrees | 任务看板优先生命周期、设备模拟预览浏览器、行内 Diff 评审、一键 PR。 |
| **Happy** | `slopus/happy` (`happy-server`) | Swift/Kotlin + Node + E2EE Relay | 零知识端到端加密（E2EE）跨端同步、加密推送通知、多人协同（Multiplayer）盯盘同一 Agent。 |
| **Multica / Emdash / Crystal / Cmux** | `multica-ai/multica`, `stravu/crystal` 等 | 多形态 | 团队 `SKILL.md` 复利沉淀（Multica）、多引擎背靠背竞速对比（Emdash/Crystal）、高信息密度多会话呼吸灯与快捷键流（Cmux）。 |
