# Agent HUD · v0.1.2

[下载 Windows x64 安装包](https://github.com/yurisonetammin/hub/releases/download/v0.1.2/Agent.HUD_0.1.2_x64-setup.exe) · [便携版 ZIP](https://github.com/yurisonetammin/hub/releases/download/v0.1.2/Agent.HUD_0.1.2_x64-portable.zip) · [发布说明与校验值](https://github.com/yurisonetammin/hub/releases/tag/v0.1.2)

Windows 原生多 AI 编程助手悬浮 HUD、用量账本、MCP 消息总线与多 Agent 项目工作台（基于 **Tauri 2 + Rust + React 19 + TypeScript**）。

---

## v0.1.2 更新

- 打开 Codex 或 Claude Code 后，HUD 根据活跃实例显示图标。点击图标查看对应额度，关闭最后一个实例后清除图标和旧额度焦点。
- 黑曜棱镜审批卡显示来源、项目、任务标题、命令和风险。允许一次后可以区分已送达、已继续和已完成。回执未确认时保留提示，可回原会话核实。需要填写答案的请求可回工作台处理。
- 工作台可选黑曜棱镜、宋韵溪山和霓虹夜城。中等宽度收起检查器，窄窗优先保留对话。改进跨会话草稿与图片隔离、历史任务定位。
- 恢复检查点前预览变更，校验内容和索引，隔离演练并先备份。支持中文和含空格的重命名路径，检测到同名冲突时停止。

[查看本版变更和验证范围](docs/releases/v0.1.2.md) · [下一阶段 Agent 任务书](docs/upgrade-0.7.10/next.md)

![黑曜棱镜 HUD 中的 Codex 审批与 Claude Code 完成卡，使用模拟数据](docs/upgrade-0.7.10/screens/v012-prism.png)

## 核心功能

### 1. 桌面 HUD 与实时交互
- **多客户端与生态识别**：覆盖 **48 种**编程助手与生态配置（Codex、Claude Code、Antigravity、Cursor、OpenCode、Kimi、TRAE、WorkBuddy、DeepSeek、Gemini CLI、Pi 等），实时汇总运行状态、等待审批、提问与计划确认。
- **刘海 / 悬浮条 / 简约视图**：支持顶/底/侧边吸附、自动隐藏、三语界面（`zh-CN` / `en` / `ja`），以及基于声明式节点树和实时截图的 HUD 布局定制。
- **剪贴板与浏览器直通**：支持全局快捷键一键导入文字或截图，配合浏览器扩展拾取页面元素与源码位置直接投入会话或工作台。

### 2. 用量账本与配额监控
- **5 类 Token 精确核算**：增量游标扫描各客户端会话日志，按官方/自定义定价与阶梯费率计算输入、输出、缓存读/写及推理费用，并避免多任务重复记账。
- **官方额度与中转站监控**：追踪 5 小时与周维度窗口消耗、燃烧速率与账户余额，所有第三方 API Key 均隔离保存于 Windows 凭据管理器。

### 3. 多 Agent 项目工作台（D1–D10）
- **自适应工作台与跨智能体时间线**：
  - **最左窄轨（`52px`）**：提供 `+` 快速创建、5 模式图标切换（会话 / 协作编排 / 媒体 / 工具 / 远程与交接）、底部多 Agent 实时配额圆环（最多 4 路）、三语切换与主题/设置入口。
  - **可折叠项目分组侧栏**：展示主机名、引擎过滤胶囊、按项目折叠的托管会话与缩进子委派（`children`）列表，以及 `pendingCount` 待批准角标。
  - **聚焦对话舞台**：右对齐蓝色用户气泡、可折叠工具调用摘要、内嵌暗色圆角批准/拒绝卡片，以及支持实时切换模型/推理深度/沙箱等级与多图附件的底部统一输入框。
  - **右侧 4 Tab 检查器**：提供跨智能体 SVG 泳道时间线（含全部/互发/出错筛选、耗时胶囊与跳转原消息）、任务与策略、Diff 改动及文件浏览。
- **常驻运行池与增量事件流（D1）**：进程复用、`WorkspaceEvent` 增量订阅与断线重连补发，支持运行中 `Steer`（引导）与消息队列。
- **多引擎接入与跨 Harness 交接（D2）**：原生托管 Codex App Server、Claude Code CLI 与 Antigravity ACP，支持模型/推理深度切换与跨引擎上下文交接（Handoff）。
- **代码交付闭环（D3）**：Git Worktree 隔离（含 Junction `.cmd` 无黑框环境初始化）、每轮自动/手动 Git Checkpoint 回滚、Diff 行内批注回流与一键 Commit/Push/PR，以及内嵌 ConPTY 终端。
- **富交互与多视图工作区（D4）**：支持思考块/工具调用详情、Claude `AskUserQuestion`/`ExitPlanMode`、Codex 权限与 Elicitation 交互卡、多图附件输入、分屏监控网格（`ManagedGrid`）与看板视图（`KanbanView`）。
- **多 Agent 编排与竞速（D5）**：共享黑板（`room_note`）、多候选隔离 Worktree Fan-out 竞速 Diff/成本对比与一键采纳合并、角色预设绑定、自定义指挥官提示词，以及带人工闸门（Human Gate）的 DAG Workflow。
- **权限治理、收件箱与自动化（D6）**：按 `(engine, cwd)` 粒度记忆放行规则（高危命令永久禁用自动放行）、统一待处理收件箱（Inbox）、仅限只读会话的 Cron 定时触发器（带 `Cooldown` 与 `daily_max`），以及基于 `gh` CLI 的 GitHub Issue/PR 启动入口。
- **分层项目记忆与 Skills 中心（D7）**：支持团队共享（`.agent-hud/memory/`）或个人私有项目记忆自动注入与全文检索（`core.md` + `topics/*.md`），以及全局/项目 `.agents/skills`、`.claude/skills` 发现、开关与任务蒸馏落盘。
- **自有资产打通与成本控制（D8）**：项目/任务预算阈值自动保护、原生会话去重归因、HUD 悬浮条与工作台双向跳转，以及浏览器拾取冷启动缓冲直达。
- **默认关闭的安全跨端远控（D9）**：基于 `ring` + `rustls` + `tungstenite` 的本地 HTTPS + WSS 网关（默认关闭且默认绑定 `127.0.0.1`）、5 分钟一次性配对码与二维码、单设备/全量即时吊销；同步桌面端暗色四区自适应 Web/PWA 控制台（`≥900px` 四栏桌面布局与窄屏抽屉，Strict CSP 零内联脚本/样式，新增 `/timeline`、`/files`、`/chat/prefs` 且默认拦截远程切换 `danger-full-access`）、SSH 只读远端仓库巡检，以及可选 X25519 + HKDF-SHA256 + AES-256-GCM 零知识 E2EE 中继协议。
- **多模态创作与工程入库（D10）**：支持 Gemini 与 OpenAI-compatible 供应商、本地参考图上传、可配分辨率/时长与批量出图（1–4 张，日配额确认后扣减）、受 Token 鉴权的本地 HTTP Range 视频流原位播放，以及资产校验导出进项目并自动通知编码成员。

---

## 快速开始与构建

安装版适合日常使用，便携版请解压到同一目录后运行 `agent-hud.exe`。升级前退出旧版托盘进程。两种发行方式任选一种，避免同时运行多个副本。

### 源码构建环境
- **操作系统**：Windows 10 / 11（x64）
- **工具链**：Rust（见 `rust-toolchain.toml`）、Node.js 与 npm、Microsoft Edge WebView2 Runtime、`git`

### 常用命令

```powershell
# 首次构建安装前端依赖
npm --prefix apps/desktop ci
# 启动桌面开发环境
powershell -ExecutionPolicy Bypass -File scripts/run-dev.ps1

# 静态红线、三语 i18n、单文件行数上限（≤333 行）与前端构建检查
npm --prefix apps/desktop run check

# Rust 全工作区测试与静态检查
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked

# 构建 Release 版本并生成 bin/ 与 Windows NSIS 安装包
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1 -Installer
```

本地程序位于 `bin`，保留同目录的 `agent-hud-hook.exe` 和 `WebView2Loader.dll`。打包脚本生成 `target/release/bundle/nsis/Agent HUD_0.1.2_x64-setup.exe`。清理 Cargo 缓存前，先把安装包归档到 `bin/installers`。正式版本可从 [GitHub Releases](https://github.com/yurisonetammin/hub/releases) 下载。

### 隔离数据目录验证

需要并行调试或避免影响日常配置时，设置独立数据目录后启动即可（独立实例锁、SQLite、凭据命名空间与管道隔离）：

```powershell
$env:AGENT_HUD_DATA_DIR = "E:\temp\agent-hud-dev"
.\bin\agent-hud.exe
```

---

## 安全设计要点
- **目录与文件 ACL**：工作台数据、TLS  leaf 凭据及私有记忆目录均通过 `hud_platform_win::acl` 收紧当前用户 DACL。
- **密钥隔离**：媒体供应商与中转站密钥存放在 Windows Credential Manager，不落入 `workspace.sqlite` 或前端状态。
- **远控最小暴露面**：远程 HTTPS+WSS 网关默认关闭；启用局域网模式须显式选择单播 IPv4 接口，拒绝无鉴权 `0.0.0.0`；高危命令默认禁止远程放行；移动控制台静态资源采用编译期 `include_bytes!` 白名单匹配，杜绝路径穿越。
- **SSH 与 Git 安全**：SSH 主机与路径严格白名单校验后以纯参数列表传给 `ssh.exe`；媒体与文件导出经 `canonicalize` 边界校验并拦截 `.git`/`.env` 覆盖。

---

## 文档索引
- [Windows HUD 与工作台分阶段升级任务书 · 上游 0.7.6–0.7.10](docs/upgrade-0.7.10/README.md)
- [本地工具与项目工作台说明](docs/agent-tools.md)
- [MCP 客户端自安装指南](docs/agent-mcp-install-guide.zh-CN.md)
- [Agent 互发消息说明](docs/agent-messaging-guide.zh-CN.md)
- [Windows 客户端能力矩阵](docs/windows-hud-client-capabilities.zh-CN.md)
- [项目工作台 10 大维度升级计划书与验收记录](docs/workspace-10d-upgrade-task-book.zh-CN.md)
