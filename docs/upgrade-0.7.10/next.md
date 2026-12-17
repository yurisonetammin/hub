# 接手 Agent 执行清单 · v0.1.2

从 [v0.1.2](https://github.com/yurisonetammin/hub/releases/tag/v0.1.2) 或包含它的分支开始。先记录提交、工作树和测试环境，保留本地改动。当前范围跳过 Antigravity，不启动、探测或测试这个客户端。未受控的用户请求不得拿来试批。

## 已有实现与证据

| 范围 | 入口和复测结果 | 待验收 |
|---|---|---|
| H0p 实例与额度 | [实例状态](../../crates/hud-core/src/state/presence.rs) 和 [显示筛选](../../apps/desktop/src/components/usage-meter/openAgents.ts) 支持按产品聚合、点击查看额度和最后实例关闭清理。模拟序列为 0 → 2 → 1 → 0 | 最小化、后台进程、多实例和双屏时延，见 L01–L09 |
| H0a–c 审批与回执 | [宿主](../../apps/desktop/src-tauri/src/hud_attention/mod.rs) 与 [卡片](../../apps/desktop/src/components/AttentionInbox.tsx) 分别处理送达、同轮输出、终态和未知回执。双击只产生一个模拟决定，取消后旧请求不再接受写入 | 真实 Codex、Claude Code 和多窗口竞争，见 H01–H12 |
| F0 恢复 | [预览与恢复](../../apps/desktop/src-tauri/src/workspace/checkpoint_preview.rs) 已在临时 Git 仓库验证中文重命名写回、目标占用、暂存状态、内容漂移和未跟踪目录 | 多文件中途失败、断电、重解析点和长路径 |
| F1/F2 会话 | [工作台](../../apps/desktop/src/windows/workspace/WorkspaceWindow.tsx) 支持按会话保留草稿，切换期间的迟到回执、同文换图和历史任务定位已用模拟数据复测 | 中文输入法组合、撤销、慢读、三主题高缩放和焦点恢复 |

[本版测量](metrics-v0.1.2.json) 使用普通审批与 100% 缩放。1200×780、860×600、720×520 的对话宽度和聊天记录高度分别为 916/429、808/280、668/200 CSS 像素。[原始基线](baseline.json) 仅供历史对照。

[黑曜棱镜审批和完成卡](screens/v012-prism.png) · [回执未知](screens/v012-uncertain.png) · [窄窗](screens/v012-narrow.png) · [高风险提示](screens/v012-risk.png)。截图均来自生产前端及模拟数据。

## 下一步按此顺序执行

1. **P0 验证真实回执。** 分别使用专用测试会话和临时项目，工作台关闭时发起无副作用请求。检查只出现一个正确项目的待办。手动允许一次后，核对驱动只写入一次、同一轮次有新输出、最后只留一张结果卡。拒绝、超时、断连、原端先答与停止都要覆盖。未知时保留提示，不能自动重发。验证返回原会话失败时保留未读。
2. **P0 验证安装与升级。** 在隔离 Windows 用户或虚拟机中测试全新安装、从 0.1.1 升级、退出、重启和卸载。检查 Hook、WebView2、快捷方式、既有配置和数据。回退先备份数据，再切换到前一版的完整程序目录。
3. **P1 做主区代码审查与性能。** 现有长路径样例的代码可见高度仅 40px。按 [F3 和 P1 验收](verification.md) 将 Diff 放入主区，1200×780 正文至少 320px。补齐时间线历史游标。记录大项目查询次数、长会话滚动和隐藏面板轮询前后差异。
4. **P1 接续协作与交付。** 先按 [分阶段计划](README.md) 完成消息诊断和投递，再做交付汇总、依赖与交接预览。模拟费用、测试数字和设计图不得当作真实结果。

## 最小回归

在仓库根目录运行。需要 Rust、Node.js、桌面依赖、Edge 及可由 Node 加载的 Playwright。以下测试使用隔离数据。

```powershell
npm --prefix apps/desktop ci
npm --prefix apps/desktop run check
node scripts/check-hud-attention.cjs
node docs/upgrade-0.7.10/probe.cjs
cargo test --release --locked -p agent-hud --bin agent-hud -- 'hud_attention::hub_tests::' 'mcp::journal_load::tests::' 'workspace::checkpoint::tests::' 'workspace::timeline::tests::' 'workspace::store::attention::tests::' 'workspace::managed::codex::tests::' 'workspace::managed::claude::tests::' 'workspace::managed::resident::tests::' --skip antigravity
```

回交时写明提交号、环境、改动文件、通过及未测编号、失败复现、截图与回退步骤。真实客户端、模拟通道和纯函数的证据分开记录。
