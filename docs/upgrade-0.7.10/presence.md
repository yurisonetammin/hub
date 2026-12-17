# H0p · 只显示已打开的 Agent，点击查看额度

> **v0.1.2**　[本版交接与实测结果](next.md) 优先。下文保留设计目标和早期基线，作为验收参考。

[总计划](README.md) · [直接决定与完成提醒](hud.md) · [可操作原型](preview.html) · [验收用例](verification.md)

**与边栏审批同批交付，优先级 P0。** 只打开 Codex，悬浮条就只有 Codex。再打开 Claude Code，出现第二个图标。同一种 Agent 开两个实例只显示一个图标，关闭最后一个后图标消失。全关后不显示任何 Agent。点图标直接打开该 Agent 的额度卡，不需要预先打开“区分 Agent”，不跳到全局统计。

![点击 Codex 显示本 Agent 的用量、额度和更新时间](screens/quota.png)

[仍有一个实例](screens/single.png) · [全部关闭](screens/empty.png) · [另一个 Agent 的额度](screens/claude.png)

## 1　为什么现状会出现多余图标

| 位置 | 核对到的行为 | 实施决定 |
| --- | --- | --- |
| 上游 [resting-agents.ts](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/resting-agents.ts) 与 [AgentSelection](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/app/src/settings/display/AgentSelection.tsx) | 配额、余额、已检测且启用的客户端都可入选。筛选没有匹配时会回退到可用集。设置倾向至少保留一个 | 借鉴排序、逐屏配置、分离图标与数据源。**不移植保底图标和筛空回退**，空集合法 |
| 本地 [collectRestingAgents](../../apps/desktop/src/components/usage-meter/restingAgents.ts#L182) | 将 accounts 和全部 sessions 合并，空集补 STANDBY_AGENTS，筛选为空时回退 discovered。历史记录、过期账号即可留下图标 | 改成先算存活集合，再左连接额度。生产无默认 Agent。设计预览可以有带“示例”字样的假数据 |
| 本地 [discover.rs](../../crates/hud-core/src/clients/discover.rs#L44) 和 [facts_windows.rs](../../crates/hud-core/src/clients/facts_windows.rs#L46) | 设置页综合安装、进程、会话推断 open。`live` 判断只看是否有匹配会话。安装发现还带 20 秒缓存 | 单独维护低延迟实例表。不要每秒重扫安装目录、启动 CLI、读取历史来判断是否打开，也不要直接复用 settings.presence |
| [RailStrip](../../apps/desktop/src/windows/RailStrip.tsx#L241)、[NotchSurface](../../apps/desktop/src/windows/NotchSurface.tsx#L195)、[RailView](../../apps/desktop/src/windows/RailView.tsx) | 单 Agent 焦点受 `separates_agents` 限制，默认 false。仅改点击处理还会被上层 effect 清空 | 显式点击优先于悬停和分组偏好，浮条、刘海一致。关掉选中 Agent 时取消焦点及未完成的 UI 更新 |
| [WorkbenchRail](../../apps/desktop/src/windows/workspace/layout/WorkbenchRail.tsx) | 工作台左下额度环目前调用 `openStatisticsWindow("sessions")`，数据来自 `workspace/budget.rs` | 复用额度卡和同一可见集合。项目树、历史、已归档、创建菜单与设置页仍能找到未运行的 Agent。会话过滤器不是桌面活动图标 |

## 2　“打开”的操作定义

用户要求的对象是当前打开的产品。下列边界是本计划建议的默认行为，可逐客户端校准。

| 观察 | 是否出现在常驻条 | 原因 |
| --- | --- | --- |
| 交互式桌面主窗口已开、最小化、失焦或任务刚结束但窗口仍在 | 是 | 闲置不等于关闭，不按“运行中”任务数过滤 |
| 有已确认身份的交互式 CLI 会话仍在，含同产品多个终端 | 是，按产品合并 | 关闭一个终端后只减少实例数，普通 shell 本身不算 Agent |
| 只剩启动器、托盘守护进程、MCP 服务、编辑器宿主、索引器、后台采集、僵尸 PID、缓存、日志或安装痕迹 | 否 | 最后一个用户界面或交互实例关闭即移除。不能因为进程同名、曾用过或有余额就显示 |
| 用户在 HUD 主动打开的托管会话仍有活跃前台会话句柄 | 是 | 按受管会话生命周期登记。会话关闭后，进程池留下的空闲 worker 不保留图标 |
| 已关闭 UI 后仍在执行的后台任务、计划任务，或仅远端的会话 | 否 | 仍能通过通用待办/未读结果入口接收事件。不能因为有待办就重建已关闭的产品图标 |
| 只读客户端能确认窗口但没有配额 | 是 | 图标显示可用状态，点击解释“未提供额度”或“尚未登录”。不把未知值当 0% |

同产品不同账号按一个图标分账户展示，产品归一化走明确定义的映射。不要按厂商名、共享 logo、文件路径子串或模型名合并两个不同产品。窗口在主屏和副屏移动不视为关闭。无法确定是否为用户打开的客户端时使用“未确认”状态，无旧实例时不新增图标。

## 3　分工与接口

**Windows 适配器负责人** 新增 `crates/hud-platform-win/src/agent_presence.rs`。只在当前登录桌面读取轻量窗口和进程生命周期信号，联合进程创建时间、窗口身份与已登记的客户端类型。桌面窗口存在是强证据，最小化仍存在。区分主窗、无主辅助窗口和退出后仍存的后台进程。交互式 CLI 用经确认的会话宿主、进程存活和有效租期，不能将普通终端、后台探测或短命版本查询算进去。已启动实例只观察，**探测、刷新及恢复绝不拉起客户端**。不采集原始命令行和窗口中的用户文本。

**核心状态负责人** 在 `crates/hud-core/src/state/` 增加可单测的实例归并器。建议用 `(kind, instanceId, generation)` 做实例键，generation 区分 PID 重用和快速重启。输入为可靠 open、close、心跳、过期、完整快照。输出 `activeAgents[{agent,instanceCount,epoch}]`。UI 不接触 PID。按生命周期事件及时更新，并用轻量批量核对兜底。明确 close 立即移除，偶发缺样不算明确关闭。轮询型客户端建议每秒一次、连续两次缺失后移除。观测器失败只保留短暂宽限并标记不可确认，不能无限保活。空结果要发布，重启只用新的有效证据恢复。接入 `HudSnapshot` 时同步 Rust 协议、TS 类型、初始值、测试和预览样例。

**前端负责人** 统一纯选择器，分别输出三个集合。以下是建议逻辑，名称不代表已有 API。

```text
打开的产品 = 有有效交互实例的产品集合
本屏图标 = 按用户顺序排列(打开的产品 ∩ 已启用产品 ∩ 本屏允许集合)
额度卡 = 仅查询被点击产品对应的账户和有效额度窗口
待办队列 = 所有有权限展示的活跃请求和未读终态，独立于图标集合
```

未设置屏幕白名单才表示不限。显式白名单和存活集无交集时，图标为零。逐屏过滤只收窄集合。检查自定义布局、收起态、`quotaGlowMetric`、`hudPanelLayout`、窗口点击区域和旧配置迁移，保证不可见图标不会留下空位、热区或发光。零图标时只保留用户允许的中性抓手/待办点，自动隐藏由原设置控制。

**额度负责人** 复用 [HoverPanel](../../apps/desktop/src/components/panel/HoverPanel.tsx)、[QuotaBlocks](../../apps/desktop/src/components/panel/QuotaBlocks.tsx)、[quotaMetrics](../../apps/desktop/src/components/panel/quotaMetrics.ts) 与 [MetricPicker](../../apps/desktop/src/components/panel/MetricPicker.tsx)。分开 `hoverAgent`、`pinnedQuotaAgent` 与 `activeDecisionId`，不要复用单个鼠标焦点。点击同图标切回之前的面板，Esc 返回，切换图标原位换卡。按下与抬起间超过拖动阈值时不触发点击。未处理的决策和已填写答案必须原样保留，有新请求时显示常驻计数及回到请求的入口。

1. 第一次点击先画已缓存的该产品数据，显示账号别名、已用/剩余口径、服务实际提供的窗口、重置时间与最近采样时间。可提供短窗/周窗、余额、24h tokens、消耗速率。没有相应字段则省略或解释，别造一个固定的 5h 窗口。不同币种、不同账号均分开。
2. 已过期的窗口标“待刷新”。授权失效、读取中、限流、无数据、仅余额、账户切换分别有独立状态。历史可显示为“上次读数”，不能把过期额度重置成已用 0%。订阅额度和离线账本估算分区。
3. 只刷新选中产品和所选账户。检查 `api.refreshAccountQuotas` 的全局语义，不能把它当单产品刷新。复用 [clients/refresh.rs](../../crates/hud-core/src/clients/refresh.rs) 去重，新增支持按来源请求的只读路径，手动模式不自动发起网络读取。以 `agent + account + epoch + requestSeq` 校验回包。关掉 A、切到 B、关闭卡片后晚到的 A 数据都不得改变 B、打开卡片或把 A 图标带回来。
4. 长内容在卡片内部滚动，待办入口固定。多个账户没有可靠绑定时让用户选择，不把第一个账户冒充为当前会话。可从卡片二级入口进统计/设置。单击图标本身不离开 HUD。

## 4　上游 HUD 还有哪些值得保留或新增

以下检查覆盖标签 v0.7.10 的实际 HUD 和设置实现，其中有早于 0.7.6 的能力。这里列为可借鉴项，不把它们都算成这五个版本的新增功能。

| 功能与参考 | 本地决策与执行编号 | 最小验收 |
| --- | --- | --- |
| [按图标速览](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/scene/AgentPeek.tsx)、[分 Agent 悬停](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/app/src/settings/display/HUDSection.tsx#L202) | H0p，保留分离悬停偏好，点击独立固定该产品额度 | 偏好关闭时点击仍生效，移开指针不闪退，拖动不误点 |
| [环、分段、条形、数字与标记](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/app/src/settings/display/HUDSection.tsx) | 本地已有四样式、间距、数字和短窗优先。H0p 让四样式共用存活集合 | 同实例列表切四种样式，图标数、顺序和账户匹配一致 |
| [按账号分组](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/panel/QuotaSection.tsx#L66)、[指标切换](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/panel/MetricPicker.tsx)、[额度进度](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/panel/SourceQuotaRow.tsx#L167) | H0p + M1，复用现有消耗率组件，补可用性和进度解释 | 切换已用/剩余口径一致。未知指标禁用并解释，跨周期不混算 |
| [额度历史、Token、会话、套餐价值及密度](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/app/src/settings/display/PanelSection.tsx) | 本地 `components/panel/` 有对应组件。H2 查缺口，保留布局顺序和自定义分组 | 关闭某区块不影响显式点击额度。修改排序后重启一致 |
| [隐藏时保留图标、细条或完全隐去](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/app/src/settings/display/RestRows.tsx#L69)、[多屏](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/app/src/settings/display/ScreenPicker.tsx) | H2，默认遵循原显示偏好。每屏单独保存，重要请求按通知策略出现 | 四边来回拖动，拔掉副屏，仍能从主屏找回。无实例不显示预设 Agent |
| [发光阈值、材质与动画](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/app/src/settings/display/GlowSection.tsx)、[飞行动效](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/scene/FlightLayer.tsx) | 本地已有多种光效与消息飞行。H2 只完善活动图标定位、分段与低动态模式 | 无目标图标时不凭空创建，不把历史高耗额度映射到当前图标。减弱动态后保留文字与图形提示 |
| [重置样式、位置、布局与撤销](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/app/src/settings/display/ResetRows.tsx) | H2，把重置范围分开，保存一层可撤销快照 | 重置位置不改图标顺序、通知状态和其他屏幕配置 |
| [额度告警](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/alerts/QuotaAlertViews.tsx)、[Hook 检查提示](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/alerts/HooksReviewAlertView.tsx)、[新回复](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/alerts/CompletionAlertView.tsx) | H1，额度与配置异常进入单独的通知队列，排在需要决定的请求后面 | 同一窗口同一阈值只提示一次。关闭通知不等于允许操作，未读提醒不恢复关闭的图标 |
| [面板草稿保存与丢弃](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/panel/PanelDraftBar.tsx)、[会话统计跳转](https://github.com/jazzenchen/agent-hud-open/blob/v0.7.10/src/packages/hud/src/panel/SessionsSection.tsx#L47) | H2 + F2，定制布局先预览、后提交，跳转传具体会话 | 丢弃后恢复原布局，预览假图标绝不污染真实悬浮条。点击历史会话进入该会话详情 |

[其余差异与版本依据](upstream.md) 的占用者标记、未投递消息、队列恢复、批量归档及设置总览与这里互补。H0p 先解决准确出现、自然消失和按需查额度，后续选项不得推迟首批交付。
