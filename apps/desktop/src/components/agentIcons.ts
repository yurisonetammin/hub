import type { AgentKind } from "../types";

const PNG_ANTIGRAVITY = new URL("../assets/agents/antigravity.png", import.meta.url).href;
const PNG_ARK = new URL("../assets/agents/ark.png", import.meta.url).href;
const PNG_CHATGPT = new URL("../assets/agents/chatgpt.png", import.meta.url).href;
const PNG_CLAUDE = new URL("../assets/agents/claude.png", import.meta.url).href;
const PNG_CLINE = new URL("../assets/agents/cline.png", import.meta.url).href;
const PNG_CODEBUDDY = new URL("../assets/agents/codebuddy.png", import.meta.url).href;
const PNG_COPILOT = new URL("../assets/agents/copilot.png", import.meta.url).href;
const PNG_CURSOR = new URL("../assets/agents/cursor.png", import.meta.url).href;
const PNG_DEEPSEEK = new URL("../assets/agents/deepseek.png", import.meta.url).href;
const PNG_DEVIN = new URL("../assets/agents/devin.png", import.meta.url).href;
const PNG_GLM = new URL("../assets/agents/glm.png", import.meta.url).href;
const PNG_GOOSE = new URL("../assets/agents/goose.png", import.meta.url).href;
const PNG_GROK = new URL("../assets/agents/grok.png", import.meta.url).href;
const PNG_GROK_BOT = new URL("../assets/agents/grok-bot.png", import.meta.url).href;
const PNG_HERMES = new URL("../assets/agents/hermes.png", import.meta.url).href;
const PNG_KILOCODE = new URL("../assets/agents/kilocode.png", import.meta.url).href;
const PNG_KIMI = new URL("../assets/agents/kimi.png", import.meta.url).href;
const PNG_MINIMAX = new URL("../assets/agents/minimax.png", import.meta.url).href;
const PNG_OPENCLAW = new URL("../assets/agents/openclaw.png", import.meta.url).href;
const PNG_OPENCODE = new URL("../assets/agents/opencode.png", import.meta.url).href;
const PNG_OPENCODE_DARK = new URL("../assets/agents/opencode-dark.png", import.meta.url).href;
const PNG_PI = new URL("../assets/agents/pi.png", import.meta.url).href;
const PNG_QODER = new URL("../assets/agents/qoder.png", import.meta.url).href;
const PNG_QODER_DARK = new URL("../assets/agents/qoder-dark.png", import.meta.url).href;
const PNG_QWEN = new URL("../assets/agents/qwen.png", import.meta.url).href;
const PNG_ROO_CODE = new URL("../assets/agents/roo-code.png", import.meta.url).href;
const PNG_TELEAGENT = new URL("../assets/agents/teleagent.png", import.meta.url).href;
const PNG_TRAE = new URL("../assets/agents/trae.png", import.meta.url).href;
const PNG_WORKBUDDY = new URL("../assets/agents/workbuddy.png", import.meta.url).href;
const PNG_XIAOMIMIMO = new URL("../assets/agents/xiaomimimo.png", import.meta.url).href;
const PNG_ZCODE = new URL("../assets/agents/zcode.png", import.meta.url).href;
const PNG_QWEN_WORK = new URL("../assets/agents/qwen-work.png", import.meta.url).href;
const SVG_OMP = new URL("../assets/agents/omp.svg", import.meta.url).href;

const GEMINI = new URL("../assets/agents/gemini.png", import.meta.url).href;
const FACTORY_DROID = new URL("../assets/agents/factory-droid.svg", import.meta.url).href;
const COMMAND_CODE = new URL("../assets/agents/command-code.png", import.meta.url).href;
const PRIME_AGENT = new URL("../assets/agents/prime-agent.png", import.meta.url).href;
const MUSE_CODE = new URL("../assets/agents/muse-code.png", import.meta.url).href;
const MANUS_STUDIO = new URL("../assets/agents/manus-studio.png", import.meta.url).href;
const STEP_CODE = new URL("../assets/agents/step-code.png", import.meta.url).href;
const PERPLEXITY = new URL("../assets/agents/perplexity.svg", import.meta.url).href;
const QWEN_DESKTOP = new URL("../assets/agents/qwen-desktop.png", import.meta.url).href;
const QWEN_DESKTOP_DARK = new URL("../assets/agents/qwen-desktop-dark.png", import.meta.url).href;
const DOUBAO_DESKTOP = new URL("../assets/agents/doubao-desktop.png", import.meta.url).href;

export const SETTINGS_WALLPAPER_URL = new URL(
  "../assets/settings-wallpaper.png",
  import.meta.url,
).href;

interface AgentIconEntry {
  url: string;
  darkUrl?: string;
  /** Monochrome template mask tinted to foreground on light/dark surfaces. */
  template?: boolean;
  /** Fixed brand tint applied via CSS mask (e.g. OpenAI #10a37f). */
  fixedTint?: string;
}

export interface AgentIconSpec {
  url: string;
  template: boolean;
  /** CSS color for masked rendering; null renders full-color source pixels. */
  tint: string | null;
}

export const AGENT_ICON_MAP: Record<AgentKind, AgentIconEntry | null> = {
  codex: { url: PNG_CHATGPT, fixedTint: "#10a37f" },
  antigravity: { url: PNG_ANTIGRAVITY },
  workbuddy: { url: PNG_WORKBUDDY },
  claude_code: { url: PNG_CLAUDE },
  cursor: { url: PNG_CURSOR, template: true },
  gemini_cli: { url: GEMINI },
  opencode: { url: PNG_OPENCODE, darkUrl: PNG_OPENCODE_DARK },
  codebuddy: { url: PNG_CODEBUDDY },
  codebuddy_cn: { url: PNG_CODEBUDDY },
  deepseek: { url: PNG_DEEPSEEK },
  grok_cli: { url: PNG_GROK, template: true },
  grok_bot: { url: PNG_GROK_BOT },
  copilot: { url: PNG_COPILOT, template: true },
  openclaw: { url: PNG_OPENCLAW },
  hermes: { url: PNG_HERMES, template: true },
  zcode: { url: PNG_ZCODE, template: true },
  qwen: { url: PNG_QWEN },
  kimi: { url: PNG_KIMI, template: true },
  pi: { url: PNG_PI, template: true },
  // Official mark from https://omp.sh/favicon.svg (fetched 2026-12-03). Redistribute only within that site's terms.
  oh_my_pi: { url: SVG_OMP },
  qoder: { url: PNG_QODER, darkUrl: PNG_QODER_DARK },
  qoder_cn: { url: PNG_QODER, darkUrl: PNG_QODER_DARK },
  qoder_work: { url: PNG_QWEN_WORK },
  trae: { url: PNG_TRAE, template: true },
  trae_cn: { url: PNG_TRAE, template: true },
  devin: { url: PNG_DEVIN },
  glm: { url: PNG_GLM },
  minimax: { url: PNG_MINIMAX },
  minimax_code: { url: PNG_MINIMAX },
  ark: { url: PNG_ARK },
  kilo: { url: PNG_KILOCODE, template: true },
  mimo_code: { url: PNG_XIAOMIMIMO, template: true },
  teleagent: { url: PNG_TELEAGENT },
  droid: { url: FACTORY_DROID },
  cline: { url: PNG_CLINE, template: true },
  roo_code: { url: PNG_ROO_CODE, template: true },
  goose: { url: PNG_GOOSE, template: true },
  kimi_work: { url: PNG_KIMI, template: true },
  qwen_work: { url: PNG_QWEN_WORK },
  command_code: { url: COMMAND_CODE },
  prime_agent: { url: PRIME_AGENT },
  muse_code: { url: MUSE_CODE },
  manus: { url: MANUS_STUDIO },
  step_code: { url: STEP_CODE },
  perplexity: { url: PERPLEXITY },
  gemini_desktop: { url: GEMINI },
  qwen_desktop: { url: QWEN_DESKTOP, darkUrl: QWEN_DESKTOP_DARK },
  doubao_desktop: { url: DOUBAO_DESKTOP },
};

function isDocumentLight(): boolean {
  return (
    typeof document !== "undefined" &&
    document.documentElement.dataset.appearance === "light"
  );
}

export function getAgentIcon(
  agent: AgentKind,
  light?: boolean,
): AgentIconSpec | null {
  const entry = AGENT_ICON_MAP[agent];
  if (!entry) return null;

  const resolvedLight = light ?? isDocumentLight();
  const url = !resolvedLight && entry.darkUrl ? entry.darkUrl : entry.url;
  const template = Boolean(entry.template);

  let tint: string | null = null;
  if (entry.fixedTint) {
    tint = entry.fixedTint;
  } else if (template) {
    tint =
      light === undefined
        ? "var(--hud-text, #f5f5f7)"
        : resolvedLight
          ? "#1d1d1f"
          : "#ffffff";
  }

  return { url, template, tint };
}

export function hasAgentIcon(agent: AgentKind): boolean {
  return AGENT_ICON_MAP[agent] !== null && AGENT_ICON_MAP[agent] !== undefined;
}
