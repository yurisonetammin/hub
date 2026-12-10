# Agent HUD Windows 客户端接入核对

2026-12-04。下表覆盖 Windows 客户端目录里的 53 项，包含 48 个智能体类型和 5 个额外客户端入口。状态来自当前源码。厂商提供的接口用于评估接入路线，双向消息需要在各厂商客户端实机验证。

## 当前版本

HUD 工具由 Agent HUD 的本地 MCP 服务提供。注册服务后，需要在 HUD 打开布局预览权限，再在新会话中验证工具。消息使用独立开关。一个客户端可以在看见 HUD 工具的同时缺少消息接收通道。发送消息还要求 HUD 能识别发件会话。

| 客户端 | 安装 HUD 工具 | Windows 消息接收 |
| --- | --- | --- |
| Codex CLI、Codex Desktop | 一键写入共享的 Codex MCP 配置 | Codex app-server，通过线程 ID 投递，取决于 CLI、线程和桌面端状态 |
| Claude Code CLI | 一键写入 | Claude Code 插件签到后可接收 |
| Cursor、TRAE、WorkBuddy | 一键写入 | 通过 Windows 完成 Hook，等待客户端结束一轮 |
| Pi、OpenCode | 一键写入 | 对应的接收插件签到后可接收 |
| DeepSeek | 本版没有一键安装，需验证当前 Harness 的 MCP 配置 | 接收插件签到后可接收 |
| ZCode、Qoder、Qoder CN、千问办公历史记录（原 Qoder Work）、TRAE CN、CodeBuddy、CodeBuddy CN、Kimi Code CLI | 本版没有一键安装 | 源码有对应的完成 Hook 通道，实机须检查客户端版本、Hook 签到和回调格式 |
| Claude Desktop、Kimi Code Desktop | 有厂商 MCP 接口，当前 HUD 无一键安装 | 两者分别与 CLI 共用 AgentKind，代码能查询插件或 Hook 签到，尚无独立的桌面投递验收 |
| Antigravity Desktop、Antigravity IDE、Antigravity CLI | 有厂商 MCP 入口，当前 HUD 无一键安装 | Windows 当前关闭投递 |
| Command Code、Prime Agent CLI、Muse Code CLI、Step Code Desktop、Factory Droid、Qwen Code、Gemini CLI、GitHub Copilot | 本版没有一键安装 | 当前无 Windows 投递适配 |
| Hermes、OpenClaw、Goose、Cline、Roo Code、Kilo Code、Oh My Pi | 本版没有一键安装 | 当前无 Windows 投递适配 |
| Manus Studio、Perplexity、Gemini Desktop、千问桌面版、豆包桌面版、千问办公、Kimi Work | 本版没有一键安装 | 当前无 Windows 投递适配 |
| Grok CLI、Grok Bot、Devin、MiniMax Code、MiMo Code、TeleAgent | 本版没有一键安装 | 当前无 Windows 投递适配 |
| GLM、MiniMax、Volcengine Ark | 当前配置项用于读取额度或账户数据 | 需要选用具体交互客户端，话由客户端会话接收 |

核对位置为 [一键安装](../apps/desktop/src-tauri/src/mcp/client_setup.rs)、[发送和可达性](../apps/desktop/src-tauri/src/mcp/clients/mod.rs)、[完成 Hook](../crates/hud-platform-win/src/stop_delivery.rs) 和 [客户端目录](../crates/hud-core/src/clients/catalog.rs)。上游列出的安装支持和本地 Windows 版实现有差异。 [上游 MCP 文档](https://agenthud.app/docs/zh/mcp/)

## Windows 接入路线

| 客户端 | 工具端 | 消息端 |
| --- | --- | --- |
| Claude Desktop | 先用官方 Windows 本地 MCP 配置验证 stdio 和工具枚举 | 普通桌面对话需要独立的会话标识及受支持的投递接口。桌面里的 Claude Code 功能按自身插件签到验收。[Anthropic](https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop) |
| Kimi Code CLI 和 Desktop | 先验证本地 mcp.json 和桌面本地工作区 | CLI 验证当前版本完成 Hook，Desktop 验证是否提供独立的会话 ID 和可用 Hook。Kimi Work 需要单独取证。[Moonshot MCP](https://www.kimi.com/code/docs/en/kimi-code-cli/customization/mcp) |
| Command Code | 按官方 MCP 文档接 stdio | 先验证 Windows 的 cmdc 用明确的会话 ID 恢复后追加一轮。已打开会话能否接收，要单独试。 [MCP](https://commandcode.ai/docs/mcp) · [CLI](https://commandcode.ai/docs/reference/cli) |
| Prime Agent CLI | 按官方 MCP 集成验证用户级配置和工具实际可调用性 | 厂商支持 Prime Agent 之间互发，接入需验证外部进程能否绑定目标 session、取得明确回执以及 Windows 环境支持。 [MCP](https://github.com/PrimeIntellect-ai/prime-agent/blob/main/packages/coding-agent/docs/mcp-integrations.md) · [Prime Agent](https://www.primeintellect.ai/blog/prime-agent) |
| Muse Code CLI | 官方 Windows 入口为 muse，按扩展文档验证 MCP | 原生 session messaging 先验证能否由外部桥接。拿到目标 ID、投递结果与回复后，再开放 HUD 跨客户端发送。 [Muse Code](https://dev.meta.ai/docs/muse-code) · [扩展文档](https://dev.meta.ai/docs/muse-code/extending) |
| Step Code Desktop | 先对照桌面版本启动的 Step runtime，验证是否沿用 CLI 的 MCP 配置 | Windows CLI 仍有版本差异。验证桌面是否能按会话 ID 续接，并分别验证原生 PowerShell 与 WSL 路径。 [官方源码](https://github.com/stepfun-ai/Step-Code) |
| Factory Droid、Gemini CLI、Qwen Code、GitHub Copilot | 均有官方 MCP 文档，优先验证本地工具安装 | Gemini CLI 和 Qwen Code 可评估由 HUD 启动并持有的 ACP 会话，Copilot 可评估官方 SDK 的会话接口。Droid 验证官方会话续接与是否能给已打开的会话投递。 [Droid](https://docs.factory.com/harness/mcp) · [Gemini CLI](https://geminicli.com/docs/cli/acp-mode/) · [Qwen Code](https://qwenlm.github.io/qwen-code-docs/en/developers/architecture/) · [Copilot](https://docs.github.com/en/copilot/how-tos/copilot-sdk/troubleshooting/compatibility) |
| Antigravity 三端 | 按三种产品分别验证厂商 MCP 配置入口 | IDE 的公开 ACP 只适用于显式创建或加载的会话。当前 Windows 关闭投递，启用前需另做产品和会话验证。 [MCP](https://antigravity.google/docs/mcp) · [ACP](https://antigravity.google/docs/ide/extensions/acp/) |
| Hermes、OpenClaw、Goose | 先验证厂商提供的 MCP 或扩展配置，WSL 环境另查路径与进程边界 | OpenClaw 可评估网关支持的已路由会话，Hermes 和 Goose 验证官方会话接口或客户端扩展。 [Hermes](https://github.com/NousResearch/hermes-agent/blob/main/website/docs/user-guide/features/mcp.md) · [OpenClaw](https://docs.openclaw.ai/cli/mcp/serve) · [Goose](https://block.github.io/mcp-jupyter/docs/quickstart/) |
| Cline、Roo Code、Kilo Code、Oh My Pi | 按具体扩展或版本验证 MCP 配置 | 识别宿主进程、工作区和会话后，再验证宿主的消息 API。OpenCode 或 Pi 的适配不能直接套用。 |
| Manus Studio、Perplexity | Manus 有自定义 MCP 连接器。Perplexity Windows 已公布应用连接器，需进一步验证能否导入自定义本地工具 | 云任务桥接须验证追加到指定任务的官方接口并保留任务 ID 和回执。云端连接器不能直接使用本机的 stdio 进程。 [Manus](https://www.manus.im/features/connectors) · [Perplexity](https://www.perplexity.ai/en-GB/hub/products/computer-for-windows) |
| Gemini Desktop、千问桌面版、豆包桌面版、千问办公、Kimi Work | 待确认每款 Windows 版有无公开自定义 MCP、插件或可配对的连接器 | 待确认厂商会话 API。Gemini CLI、Qwen Code、Kimi Code CLI 和旧 Qoder Work 的接口各自属于原客户端。 |
| Grok CLI、Grok Bot、Devin、MiniMax Code、MiMo Code、TeleAgent | 先确认产品、版本与厂商支持的 MCP 或插件入口 | 有任务 API 时，先验证指定会话接收；本地客户端优先验证有会话 ID 的 API 或 Hook。 |

Windows 验收至少包含三项。新会话能列出并调用 get_hud。当前会话能由 Agent HUD 稳定识别为发件方。两条不同会话能各自收到一次消息和回复，回执能区分排队、已接收、失败和不确定。CLI 能恢复历史会话的结果与桌面已打开会话的实时投递分别记录。

## 图标来源

- 千问办公使用本机已安装版启动器的图标。旧记录共用这张图和一套绿色机器人造型，实际额度仍按原账户记录查询。
- Command Code、Prime Agent、Muse Code、Manus Studio、Step Code 和 Factory Droid 使用文档或产品站图标。Prime Agent 使用 Prime Intellect 的站点图标，Muse Code 使用 Meta 开发者站图标。 [Command Code](https://commandcode.ai/docs) · [Prime Intellect](https://www.primeintellect.ai/blog/prime-agent) · [Meta](https://dev.meta.ai/products/muse-code) · [Manus](https://manus.im/desktop) · [Step Code](https://platform.stepfun.com/step-code) · [Factory](https://docs.factory.com/harness/mcp)
- Gemini、千问桌面版、豆包使用各自官网下载或官网界面引用的图标。Perplexity 的矢量资源来自 Lobe Icons。 [Gemini](https://gemini.google/desktop/) · [千问](https://www.qianwen.com/chat/) · [豆包](https://www.doubao.com/download/desktop) · [Perplexity 图标](https://github.com/lobehub/lobe-icons/blob/master/packages/static-svg/icons/perplexity-color.svg)
