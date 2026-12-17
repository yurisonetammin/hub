# H0 · 在 HUD 边栏做决定，让原轮次继续

> **v0.1.2**　[本版交接与实测结果](next.md) 优先。下文保留设计目标和早期基线，作为验收参考。

[总计划](README.md) · [上游差异](upstream.md) · [验收矩阵](verification.md) · [侧栏交互演示](preview.html)

**第一项可交付功能。** 我在编辑器里工作时，边栏告诉我哪个 Agent 正在等我。点一次“仅本次允许”就能让原请求继续，不用打开工作台、再点继续或重发提示词。需要我选方案、填写答案或看计划时，在同一位置给出对应控件。任务完成后我可以从边栏看结果、打开原会话或交付记录。无法写回的客户端只显示“去原客户端处理”。

![侧栏等待授权，示例状态](screens/hud.png)

[等待回执](screens/pending.png) · [原轮次继续](screens/running.png) · [任务完成](screens/done.png) · [需要选择](screens/question.png) · [需要确认计划](screens/plan.png) · [原端处理](screens/fallback.png)

## 一、上游怎么做，本地缺在哪一段

| 环节 | 上游 v0.7.10 的做法 | 本地已核对的代码与差距 |
| --- | --- | --- |
| 请求登记 | [requests.rs](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/core/src/requests.rs) 集中持有活跃请求。协议适配器负责具体内容，连接负责回传，请求正文不作为常规历史持久化 | [approval_submission.rs](../../crates/hud-core/src/state/approval_submission.rs) 已有请求 ID、会话、风险、期限和 responder。[lib.rs](../../apps/desktop/src-tauri/src/lib.rs) 的命名管道等待决定，[response.rs](../../crates/hud-hook/src/response.rs) 按客户端编码。复用这条路 |
| 侧栏展示 | [useSceneAlerts](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/scene/useSceneAlerts.ts) 区分本屏允许展示的请求及消息。[待处理列表](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/alerts/PendingEventRows.tsx) 和 [工具卡](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/permissions/PermissionToolCard.tsx) 保留操作区，长正文内部滚动 | [snapshot_stream.rs](../../apps/desktop/src-tauri/src/snapshot_stream.rs) 按审批数量增长或新 reply ID 打开目标屏抽屉。A 结束且 B 新来时总数可能相同。`while let Ok` 遇到广播落后也可能直接结束。改为按 ID 集合和版本差判断，有缺口时重新拉状态 |
| 作答与送达 | [answer.rs](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/core/src/requests/answer.rs) 检查请求类型、选项及有效性，再回到对应发送端。[deliveries.rs](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/core/src/requests/deliveries.rs) 与 [request-delivery.ts](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/scene/request-delivery.ts) 单独追踪未确认的原生答复 | [InteractionCards](../../apps/desktop/src/components/InteractionCards.tsx) 有提问、计划、批准，调用 `resolve_approval`。[approval_resolution.rs](../../crates/hud-core/src/state/approval_resolution.rs) 的成功值表明 responder 收到了决定，不能单独证明工具已执行。保留原生回执和超时回退 |
| 工作台托管 | 借鉴上游“多个界面，共用同一份活跃请求”的行为。托管桥接是本地设计 | [workspace.rs](../../apps/desktop/src-tauri/src/workspace.rs) 事件发给 `hud-workspace`。[budget::mirror](../../apps/desktop/src-tauri/src/workspace/budget.rs) 把状态映射为 `workspace-managed:{chat}`，`approval` 可显示为等待，但镜像本身没有可答复的原始请求。`workspace_action` 又限工作台窗口。必须在 Rust 宿主补一条窄的决定通路 |
| 结束通知 | [island_events.rs](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/crates/core/src/island_events.rs#L84) 识别完成、失败、受限等结果，完成按来源、会话、轮次去重。[CompletionAlertView](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/alerts/CompletionAlertView.tsx) 有返回入口和无正文提示 | [lifecycle.rs](../../crates/hud-core/src/state/lifecycle.rs) 已有回复预览、SessionDone/SessionError。受管状态落回 Idle 不能证明成功。补充确切的轮次终态与 `TaskUpdated`，完成不依赖有无正文，通知已读和任务完成独立 |

[0.7.8 的重启恢复](https://github.com/jazzenchen/agent-hud-open/releases/tag/v0.7.8) 是用户体验目标。活跃通道在内存中，复原卡片必须先向原端重新确认。旧令牌、缓存中的等待状态或旧截图都不能直接用来批准。

## 二、按可用能力显示动作

| 事件 | 侧栏卡片和动作 | 写回与结束条件 |
| --- | --- | --- |
| 工具、命令、文件变更 | 项目、Agent、工作目录、风险、完整可展开的内容、授权范围。普通请求固定“拒绝 / 仅本次允许” | 原生走现有 `ApprovalDecision`。受管调用 `Approval`，默认不传 remember。只答复本次调用 |
| 结构化问题 | 显示问题、单选或多选、选项预览和必要的补充输入。必填项不全禁用提交 | 原生 `Answer` 或受管 `AnswerQuestion`。按照原协议的 question ID 构造 answers，服务端拒绝越界和缺项 |
| 计划、补充信息、权限范围 | 计划可展开和填修订意见。征询表单按原字段呈现。权限明列申请项，默认只本轮 | 原生 `ApprovePlan/KeepPlanning` 或受管 `DecidePlan/AnswerElicitation/GrantPermissions`。不支持的类型回到原端，不套用通用同意 |
| 工作流关卡、媒体草稿 | 明确标注将解锁的节点、产物和费用影响。第一版只定位待办 | 后续分别对接 workflow gate、媒体审核专用接口。审批命令不能通用于这两类对象 |
| 自由文本求助、只读日志或仅识别进程 | “待你回复”或“去原客户端”。仅有回复能力时可明确显示“发消息” | 不伪造请求，不根据“需要确认”等文本生成可批准卡。回复不能代替授权 |
| 完成、失败、停止、受限 | 独立的只读结果卡，显示结果摘要、文件数、测试证据、耗时和未读点。可返回会话、查看交付、已读 | 只有确定成功才用完成色。无报告显示“本轮已结束，暂无测试记录”。错误显示原因和查看日志，不自动重试整轮 |

高风险卡显示具体风险和原始范围。禁止默认放行、记住规则和快捷键盲批。只有当原协议允许且用户看清完整内容后，才能按既有高风险确认策略操作。不得把上游某一个客户端的能力外推到所有接入的 Agent。

## 三、建议的实现顺序

### H0a · 宿主把事件归到同一条记录

1. 新建 `apps/desktop/src-tauri/src/hud_attention/`，建议拆 `mod.rs / project.rs / decide.rs / outcomes.rs`，宿主负责跨模块协调。不要让 `hud-core` 反向依赖桌面工作台。现有 [events.rs](../../apps/desktop/src-tauri/src/workspace/events.rs) 是 500 条内存事件环，重启后不可当作永久日志。
2. 输入一接 `HudSnapshot.approvals / native_receipts / reply_preview`，输入二接 `WorkspaceEvent::ChatState / TaskUpdated / AttentionChanged` 以及托管驱动的确切轮次结束信号。仅在缺失时从 [store/chats.rs](../../apps/desktop/src-tauri/src/workspace/store/chats.rs) 和 inbox 定向回查。不要因每个 token 查询一次数据库。工作台未打开时也要可用。
3. 后端保留 `source + clientInstance + session/chat + turn + requestId/token + generation` 到等待者的映射。生成不含令牌的 `attentionId`。同一原生请求被 Hook 与托管重复观测时，用经验证的原始调用 ID 做别名合并，保留唯一可写通路。缺少稳定关联时只展示状态或明确两个来源，禁止按标题和指令模糊合并或同时回写。
4. 侧栏仅读脱敏投影。建议接口如下，名称均为新增提案，现阶段尚未注册。

```ts
type Attention = {
  id: string, rev: number, source: "hook" | "native" | "managed" | "task",
  target: { project?: string, room?: string, chat?: string, session?: string,
            task?: string, turn?: string, delivery?: string },
  kind: "tool" | "question" | "plan" | "elicitation" | "permissions" |
        "gate" | "message" | "completed" | "error" | "stopped" | "limited",
  phase: "open" | "sending" | "sent" | "resumed" | "denied" |
         "external" | "unknown" | "expired" | "resolved" | "finished",
  title: string, summary: string, agent: string, cwd?: string,
  actions: string[], risk?: string, createdAt: number, expiresAt?: number,
  seen: boolean
}
type Decision = { id: string, expectedRev: number, nonce: string,
                  action: string, fields?: Record<string, unknown> }
```

`hud_attention_snapshot` 返回 `epoch, seq, items`，`hud://attention` 只发新增、变更和移除。先订阅再取快照，丢帧、`Lagged`、epoch 改变或重新可见时补快照。`hud_attention_detail(id)` 供受信本机卡片取必需的完整内容，避免把原始参数、图片和令牌广播给全部窗口。桌面提醒和锁屏默认仅给计数。

### H0b · 一次操作只到原请求一次

1. 新增 `hud_attention_decide`，核对真实调用窗口标签和主机登记的窗口，限定本机 HUD 与工作台。保留 `workspace_only`，不要给悬浮窗开放所有 `workspace_action`。不从前端接收目标进程、任意命令、原始 token 或目的路径。远程及预览窗口继续使用自身权限，不能借新接口越权。
2. 在同一后端入口核验请求未过期、所需动作在允许集合内、问题答案和计划字段合法、原请求仍在等待。用 `id + expectedRev` 原子认领，`nonce` 幂等。先认领，释放锁，再做 I/O。重复 nonce 返回原结果，另一入口若已认领则返回“已由其他窗口处理”并刷新。工作台、快捷键、HUD、允许的远程操作都要落到同一认领点。
3. 原生/Hook 复用 `HudStateManager::resolve_approval` 与原始 responder。受管由宿主内部调用 [managed.rs](../../apps/desktop/src-tauri/src/workspace/managed.rs) 的同一组动作，按最新卡片统一校验类型和 token。现有 [actor.rs](../../apps/desktop/src-tauri/src/workspace/managed/actor.rs) 的 `reply` 发出 `Control::Decide` 后立即取快照，可能拿到旧值。给 Decide 增加一次性回执，在 [Codex](../../apps/desktop/src-tauri/src/workspace/managed/codex.rs#L87) 和 [Claude](../../apps/desktop/src-tauri/src/workspace/managed/claude.rs#L130) 消费该 token、写回或确定失效后发送精确结果。驱动不得静默吞掉不匹配的 token。
4. 原端在收到批准后自行继续同一轮。**绝不通过额外发送“继续”、创建新会话、模拟键盘或重跑命令来实现恢复。** 只有能确认属于原 turn 的后续工具/输出/进度或确切运行事件才显示“已继续”。本地点击后乐观更新的 Running、消息入队、管道写成功本身都不算。
5. 操作后保留原卡直到结果可解释。若另一请求还在等待则转到下一条，不能提前展示全会话运行。明确的未发送失败可刷新后重试。写入结果不明时保留记录，提示查看原端，禁止无条件重投。若轮次先完成，直接进入终态，不再闪回运行。

| 当前状态 | 证明事件 | 下一步 |
| --- | --- | --- |
| 等待 | 本次决定被后端认领 | 禁用本卡，显示“正在提交” |
| 正在提交 | 已写给原连接或适配器确认接收 | “已送达，等待继续”，不新增请求 |
| 已送达 | 同轮进度确定，或该轮还有别的待决项 | “已继续”或下一待决项 |
| 等待或提交中 | 已被原端处理、过期、通道断开、确认冲突 | 标注对应原因。状态未知时只查证，不重复投递 |
| 运行中 | 同轮完成、失败、停止、受限 | 生成唯一的只读结果。新的 turn 独立计数 |
| 结果未读 | 用户明确已读或成功打开该结果 | 清除该条未读，保留可找回的记录 |

### H0c · 边栏显示和通知策略

- `RailView/RailStrip` 展示待决数和未读结果点，`DrawerView → HoverPanel → InteractionCards` 内优先展示待决卡，保留原有配额、会话、账本。多条时展示当前条和队列，正在填写的答案不被新请求抢走。高风险优先，其次按明确到期时间和创建顺序。其他屏幕只同步角标，只有目标屏展开。侧栏不抢编辑器键盘焦点，点击输入控件后再给焦点。
- 新请求自动露出紧凑卡，内容过长只滚动正文。在窄边栏仍保留“拒绝 / 仅本次允许”。关闭卡片只收起，不能视为拒绝。完成卡允许短暂停留后收起，保留未读点。建议默认 6 秒，悬停暂停。勿扰、全屏隐藏或锁屏时不强行弹出、发声或显示私密内容，恢复后汇总。统一处理 `snapshot_stream` 中自动展开前的取消折叠逻辑。
- 新完成按 `source + canonicalSession + turn + resultKind` 去重。稳定的任务 ID 可关联同一回合的展示，但任务与回合不一定一一对应。无 ID 时以宿主分配的执行代号区分两次相同文本。重启不重复播报旧历史。已读只更新对应结果。完成卡在交付中心尚未开发时先提供“返回会话”，不出现空链接。
- 原生外部会话走已有原端导航。工作台任务用 `open_workspace_window(task)`，托管会话用 `focus_workspace_chat`。保留 room/chat/task/turn 关联。目标不存在时呈现原因，不能跳到列表第一条。
- 后端仅持久化最少的索引、已读、投递摘要、时间及关联记录。重启后先校验活跃连接或原端重新发布的请求，不能重放上次批准。日志中不记录 token、原始问题答案、私密命令或附件。

## 四、第一阶段交付门槛

验收使用 [H01–H12](verification.md) 全部用例。至少交两条可核查的完整记录，一条为 Hook/原生模拟请求，一条为托管协议子进程替身。每条保留“收到请求、侧栏显示、用户决定、驱动写回、同轮后续事件、完成、已读”的时间顺序、匿名化 ID 和实际写回次数。首次集成不依赖真实账号。广告牌式动画或只切换前端状态不能代替这两条记录。
