import type { AgentKind } from "../types";

export interface AgentMeta {
  label: string;
  short: string;
  family: string;
  badgeBg: string;
  badgeText: string;
  ring: string;
}

interface Palette {
  badgeBg: string;
  badgeText: string;
  ring: string;
}

const P = {
  emerald: { badgeBg: "bg-emerald-500/15", badgeText: "text-emerald-300", ring: "ring-emerald-400/35" },
  sky: { badgeBg: "bg-sky-500/15", badgeText: "text-sky-300", ring: "ring-sky-400/35" },
  violet: { badgeBg: "bg-violet-500/15", badgeText: "text-violet-300", ring: "ring-violet-400/35" },
  amber: { badgeBg: "bg-amber-500/15", badgeText: "text-amber-300", ring: "ring-amber-400/35" },
  cyan: { badgeBg: "bg-cyan-500/15", badgeText: "text-cyan-300", ring: "ring-cyan-400/35" },
  indigo: { badgeBg: "bg-indigo-500/15", badgeText: "text-indigo-300", ring: "ring-indigo-400/35" },
  teal: { badgeBg: "bg-teal-500/15", badgeText: "text-teal-300", ring: "ring-teal-400/35" },
  blue: { badgeBg: "bg-blue-500/15", badgeText: "text-blue-300", ring: "ring-blue-400/35" },
  rose: { badgeBg: "bg-rose-500/15", badgeText: "text-rose-300", ring: "ring-rose-400/35" },
  fuchsia: { badgeBg: "bg-fuchsia-500/15", badgeText: "text-fuchsia-300", ring: "ring-fuchsia-400/35" },
  orange: { badgeBg: "bg-orange-500/15", badgeText: "text-orange-300", ring: "ring-orange-400/35" },
  lime: { badgeBg: "bg-lime-500/15", badgeText: "text-lime-300", ring: "ring-lime-400/35" },
  purple: { badgeBg: "bg-purple-500/15", badgeText: "text-purple-300", ring: "ring-purple-400/35" },
  pink: { badgeBg: "bg-pink-500/15", badgeText: "text-pink-300", ring: "ring-pink-400/35" },
  slate: { badgeBg: "bg-slate-500/20", badgeText: "text-slate-200", ring: "ring-slate-400/35" },
} satisfies Record<string, Palette>;

function m(label: string, short: string, family: string, p: Palette): AgentMeta {
  return { label, short, family, ...p };
}

export const ALL_AGENTS: AgentKind[] = [
  "codex",
  "antigravity",
  "workbuddy",
  "claude_code",
  "cursor",
  "gemini_cli",
  "opencode",
  "codebuddy",
  "codebuddy_cn",
  "deepseek",
  "grok_cli",
  "grok_bot",
  "copilot",
  "openclaw",
  "hermes",
  "zcode",
  "qwen",
  "kimi",
  "pi",
  "oh_my_pi",
  "qoder",
  "qoder_cn",
  "qoder_work",
  "trae",
  "trae_cn",
  "devin",
  "glm",
  "minimax",
  "minimax_code",
  "ark",
  "kilo",
  "mimo_code",
  "teleagent",
  "droid",
  "cline",
  "roo_code",
  "goose",
  "kimi_work",
  "qwen_work",
  "command_code",
  "prime_agent",
  "muse_code",
  "manus",
  "step_code",
  "perplexity",
  "gemini_desktop",
  "qwen_desktop",
  "doubao_desktop",
];

const QWEN_WORK_META = m("千问办公", "QWw", "alibaba", P.emerald);

export const AGENT_META: Record<AgentKind, AgentMeta> = {
  codex: m("Codex", "CX", "openai", P.emerald),
  antigravity: m("Antigravity", "AG", "google", P.sky),
  workbuddy: m("WorkBuddy", "WB", "tencent", P.violet),
  claude_code: m("Claude Code", "CC", "anthropic", P.amber),
  cursor: m("Cursor", "CR", "cursor", P.cyan),
  gemini_cli: m("Gemini CLI", "GM", "google", P.indigo),
  opencode: m("OpenCode", "OC", "opencode", P.teal),
  codebuddy: m("CodeBuddy", "CB", "tencent", P.violet),
  codebuddy_cn: m("CodeBuddy CN", "CCn", "tencent", P.purple),
  deepseek: m("DeepSeek", "DS", "deepseek", P.blue),
  grok_cli: m("Grok CLI", "GK", "xai", P.slate),
  grok_bot: m("Grok Bot", "GB", "xai", P.slate),
  copilot: m("GitHub Copilot", "CP", "github", P.sky),
  openclaw: m("OpenClaw", "CL", "openclaw", P.rose),
  hermes: m("Hermes", "HM", "nous", P.orange),
  zcode: m("ZCode", "ZC", "zhipu", P.blue),
  qwen: m("Qwen Code", "QW", "alibaba", P.indigo),
  kimi: m("Kimi", "KM", "moonshot", P.cyan),
  pi: m("Pi", "PI", "pi", P.fuchsia),
  oh_my_pi: m("Oh My Pi", "OP", "pi", P.pink),
  qoder: m("Qoder", "QD", "alibaba", P.indigo),
  qoder_cn: m("Qoder CN", "QDc", "alibaba", P.indigo),
  qoder_work: QWEN_WORK_META,
  trae: m("TRAE", "TR", "bytedance", P.emerald),
  trae_cn: m("TRAE CN", "TRc", "bytedance", P.teal),
  devin: m("Devin", "DV", "cognition", P.cyan),
  glm: m("GLM", "GL", "zhipu", P.blue),
  minimax: m("MiniMax", "MM", "minimax", P.rose),
  minimax_code: m("MiniMax Code", "MC", "minimax", P.pink),
  ark: m("Volcengine Ark", "AK", "bytedance", P.orange),
  kilo: m("Kilo Code", "KL", "opencode", P.lime),
  mimo_code: m("MiMo Code", "MO", "opencode", P.amber),
  teleagent: m("TeleAgent", "TA", "opencode", P.teal),
  droid: m("Factory Droid", "DR", "factory", P.orange),
  cline: m("Cline", "CN", "cline", P.fuchsia),
  roo_code: m("Roo Code", "RC", "cline", P.purple),
  goose: m("Goose", "GS", "block", P.lime),
  kimi_work: m("Kimi Work", "KW", "moonshot", P.cyan),
  qwen_work: QWEN_WORK_META,
  command_code: m("Command Code", "CM", "commandcode", P.lime),
  prime_agent: m("Prime Agent", "PA", "prime", P.amber),
  muse_code: m("Muse Code", "MU", "meta", P.rose),
  manus: m("Manus Studio", "MN", "manus", P.teal),
  step_code: m("Step Code", "SC", "stepfun", P.purple),
  perplexity: m("Perplexity", "PX", "perplexity", P.slate),
  gemini_desktop: m("Gemini Desktop", "GD", "google", P.indigo),
  qwen_desktop: m("千问桌面版", "QWd", "alibaba", P.indigo),
  doubao_desktop: m("豆包桌面版", "DB", "bytedance", P.pink),
};

export function getAgentMeta(agent: AgentKind | string): AgentMeta {
  if (agent in AGENT_META) {
    return AGENT_META[agent as AgentKind];
  }
  return m(String(agent), String(agent).slice(0, 2).toUpperCase(), "other", P.slate);
}

export function accountProviderLabel(agent: AgentKind, provider?: string | null): string {
  if (agent === "qoder_work" && /^qoder[-_ ]?work$/i.test(provider?.trim() ?? "")) {
    return QWEN_WORK_META.label;
  }
  return provider || getAgentMeta(agent).label;
}

export const WEB_SIGN_IN_AGENTS: ReadonlySet<AgentKind> = new Set([
  "workbuddy",
  "cursor",
  "trae",
  "trae_cn",
  "qoder",
  "qoder_cn",
]);
