import type { AgentKind } from "../../../types";

export interface ClientFeature {
  id: string;
  state: string;
  operable: boolean;
  value: boolean | null;
  reason: string | null;
}

export interface InstallCandidate {
  path: string;
  source: string;
  usable: boolean;
  reason: string | null;
}

export interface ClientInstallation {
  client_id: string;
  kind: string;
  presence: string;
  installed: boolean;
  selected: string | null;
  selected_source: string | null;
  selected_reason: string | null;
  version: string | null;
  candidates: InstallCandidate[];
  probed: string[];
  custom_path: string | null;
  custom_problem: string | null;
  unusable_reason: string | null;
  /** The program that opens the client itself. */
  open_program: string | null;
  open_reason: string | null;
  /** The program Agent HUD starts a session with; null for a client that can
   * only be opened. */
  start_program: string | null;
  start_reason: string | null;
  findings: ClientFinding[];
}

export interface ClientCapability {
  op: string;
  supported: boolean;
  reason: string | null;
}

/** One answered question about a client, with the evidence it stands on.
 * Installing, opening, starting a session, reaching a session, sending and
 * stopping are separate answers and are never merged into one boolean. */
export interface ClientFinding {
  item: string;
  /** `yes` / `no` / `unknown`; a question that was not asked stays unknown. */
  state: string;
  reason: string | null;
  evidence: string[];
}

export interface ClientCard {
  id: string;
  agent: AgentKind;
  label: string;
  vendor: string;
  legacy: boolean;
  rank: number;
  presence: string;
  evidence: string[];
  enabled: boolean;
  features: ClientFeature[];
  account_ids: string[];
  merged: boolean;
  merge_peers: string[];
  quota_role: string;
  refresh: string;
  launch_path: string | null;
  unverified: string[];
  install: ClientInstallation;
  capabilities: ClientCapability[];
  /** Every answered question about this client, each with its own evidence. */
  findings: ClientFinding[];
  connected: boolean;
}

export interface ClientPrefPatch {
  enabled?: boolean;
  live?: boolean;
  notify_done?: boolean;
  answer?: boolean;
  auto_approve?: boolean;
}

/** One verified Windows delivery route of a client, as the backend answers
 * it: whether it can reach that client's sessions, why not when it cannot,
 * and whether it can insert into a running turn. */
export interface DeliveryRouteOption {
  route: string;
  reaches: boolean;
  reason: string | null;
  /** Whether it puts a prompt of its own into the client's sessions. */
  delivers: boolean;
  steers: boolean;
}

/** What the backend adds to the messaging preferences it serializes: the
 * choices in effect and what each client's routes are. Both are computed
 * there, so the interface never decides which routes a client has. */
export interface DeliveryPrefs {
  deliveryRoutes?: Record<string, string>;
  routeOptions?: Record<string, DeliveryRouteOption[]>;
}

/** One diagnosed component of a client, structurally what the diagnostics
 * backend returns. */
export interface DiagCapability {
  state: string;
  reason: string | null;
  actions: string[];
  evidence?: unknown;
}

/** What `client_services` answers for one client. */
export interface ClientServiceState {
  messages: string;
  atStop: boolean;
  mcpId: string | null;
}

/** The four ways an item stands: it works now, it works once something is
 * configured, something else does it, or nothing does. */
export type CapabilityKind = "supported" | "needs_config" | "elsewhere" | "unsupported";

/** One item of the capability matrix, decided from backend fields only. */
export interface CapabilityRow {
  id: string;
  kind: CapabilityKind;
  /** A word the catalogs translate, or the backend's own sentence. */
  reason: string | null;
  /** True when the backend withheld its reason for this state. */
  withheld: boolean;
  evidence: string[];
  actions: string[];
}

/** The MCP client each card's Agent HUD tools live in. The diagnostics
 * backend names clients by their own configuration, which is not always the
 * card's id: Claude Code CLI and Codex CLI and Desktop share one entry each,
 * and the ZCode, Qoder and Kimi entries have no card of the same name. */
const MCP_CLIENT_BY_CARD: Record<string, string> = {
  claude_code: "claude",
  "claude-desktop": "claude-desktop",
  codex: "codex",
  "codex-desktop": "codex",
  antigravity: "antigravity",
  "antigravity-ide": "antigravity",
  "antigravity-cli": "antigravity",
  cursor: "cursor",
  trae: "trae",
  trae_cn: "trae-cn",
  workbuddy: "workbuddy",
  codebuddy: "codebuddy",
  codebuddy_cn: "codebuddy-cn",
  opencode: "opencode",
  kilo: "kilo",
  mimo_code: "mimo-code",
  teleagent: "teleagent",
  pi: "pi",
  oh_my_pi: "oh-my-pi",
  kimi: "kimi",
  "kimi-desktop": "kimi",
  zcode: "zcode",
  openclaw: "openclaw",
  qoder: "qoder",
  qoder_cn: "qoder-cn",
  qoder_work: "qoder-work",
  deepseek: "deepseek",
  gemini_cli: "gemini-cli",
  qwen: "qwen",
  copilot: "copilot",
  droid: "droid",
  command_code: "command-code",
  prime_agent: "prime-agent",
  muse_code: "muse-code",
  step_code: "step-code",
  hermes: "hermes",
  goose: "goose",
  cline: "cline",
  roo_code: "roo-code",
  devin: "devin",
  grok_cli: "grok-cli",
  minimax_code: "minimax-code",
};

/** The MCP client a card's tools are configured in, or null when Agent HUD
 * has no one-click configuration for that client. */
export function mcpClientOf(cardId: string, reported: string | null | undefined): string | null {
  return reported ?? MCP_CLIENT_BY_CARD[cardId] ?? null;
}

/** How each diagnosed state reads: the catalog key, the pill's tone, and
 * whether the backend's own reason may be shown.
 *
 * `cut` is what the backend answers when a client's process is up and no
 * Agent HUD tool server is running. That is not proof that an update happened
 * or which session lost its tools, so the reason is withheld and the state
 * reads as no connection detected. */
export const TOOL_STATE: Record<string, { key: string; tone: "green" | "blue" | "amber" | "red" | "neutral"; reason: boolean }> = {
  not_installed: { key: "clients.tools_not_installed", tone: "neutral", reason: true },
  removed: { key: "clients.tools_removed", tone: "amber", reason: true },
  turned_off: { key: "clients.tools_turned_off", tone: "amber", reason: true },
  unreadable: { key: "clients.tools_unreadable", tone: "red", reason: true },
  configured: { key: "clients.tools_configured", tone: "blue", reason: true },
  connected: { key: "clients.tools_connected", tone: "green", reason: true },
  path_invalid: { key: "clients.tools_path_invalid", tone: "red", reason: true },
  update_pending: { key: "clients.tools_update_pending", tone: "amber", reason: true },
  cut: { key: "clients.tools_no_connection", tone: "amber", reason: false },
  unknown: { key: "clients.tools_unknown", tone: "neutral", reason: false },
};

export function toolState(state: string | null | undefined) {
  return TOOL_STATE[state ?? "unknown"] ?? TOOL_STATE.unknown;
}

/** The actions a diagnosed state offers, in the order they are worth trying.
 * `prepare` belongs to the Claude Code plugin and is run through its own
 * command rather than the MCP setup actions. */
export const TOOL_ACTIONS: Record<string, string> = {
  install: "tools.action_install",
  remove: "tools.action_remove",
  turn_on: "clients.tools_action_turn_on",
  update: "clients.tools_action_update",
  prepare: "clients.tools_action_prepare",
};

const VENDOR_LABEL: Record<string, { zh: string; en: string; ja: string }> = {
  openai: { zh: "OpenAI", en: "OpenAI", ja: "OpenAI" },
  anthropic: { zh: "Anthropic", en: "Anthropic", ja: "Anthropic" },
  google: { zh: "Google", en: "Google", ja: "Google" },
  moonshot: { zh: "月之暗面", en: "Moonshot", ja: "Moonshot" },
  alibaba: { zh: "阿里", en: "Alibaba", ja: "Alibaba" },
  zhipu: { zh: "智谱", en: "Zhipu", ja: "Zhipu" },
  bytedance: { zh: "字节", en: "ByteDance", ja: "ByteDance" },
  minimax: { zh: "MiniMax", en: "MiniMax", ja: "MiniMax" },
};

export function vendorLabel(vendor: string, lang: string): string {
  const row = VENDOR_LABEL[vendor];
  if (!row) return vendor;
  if (lang === "zh-CN") return row.zh;
  if (lang === "ja") return row.ja;
  return row.en;
}
