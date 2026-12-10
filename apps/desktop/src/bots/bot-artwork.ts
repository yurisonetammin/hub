// Synchronous procedural 256x256 vector artwork canvases for every AgentKind.
// Used for BotForm radial outlines, color-field sampling, and still-frame logos.
import type { AgentKind } from "../types";

const cache = new Map<string, HTMLCanvasElement>();

const AGENT_COLORS: Record<string, [string, string]> = {
  codex: ["#10b981", "#34d399"],
  antigravity: ["#38bdf8", "#6366f1"],
  workbuddy: ["#00cd8c", "#7dd76d"],
  claude_code: ["#d97757", "#f59e0b"],
  cursor: ["#22d3ee", "#0ea5e9"],
  gemini_cli: ["#60a5fa", "#a78bfa"],
  opencode: ["#14b8a6", "#2dd4bf"],
  codebuddy: ["#5570da", "#369dab"],
  codebuddy_cn: ["#7c3aed", "#369dab"],
  deepseek: ["#3b82f6", "#6366f1"],
  grok_cli: ["#94a3b8", "#e2e8f0"],
  grok_bot: ["#94a3b8", "#f1f5f9"],
  copilot: ["#38bdf8", "#818cf8"],
  openclaw: ["#f43f5e", "#e11d48"],
  hermes: ["#fb923c", "#f97316"],
  zcode: ["#3b82f6", "#2563eb"],
  qwen: ["#6366f1", "#a855f7"],
  kimi: ["#06b6d4", "#3b82f6"],
  pi: ["#d946ef", "#e879f9"],
  oh_my_pi: ["#ec4899", "#f472b6"],
  qoder: ["#22c55e", "#4ade80"],
  qoder_cn: ["#22c55e", "#4ade80"],
  qoder_work: ["#08764d", "#19c78e"],
  qwen_work: ["#08764d", "#19c78e"],
  trae: ["#10b981", "#14b8a6"],
  trae_cn: ["#14b8a6", "#06b6d4"],
  devin: ["#22d3ee", "#06b6d4"],
  glm: ["#2563eb", "#60a5fa"],
  minimax: ["#fb7185", "#e879f9"],
  minimax_code: ["#ec4899", "#fb7185"],
  ark: ["#f97316", "#facc15"],
  kilo: ["#84cc16", "#a3e635"],
  mimo_code: ["#f59e0b", "#fbbf24"],
  teleagent: ["#14b8a6", "#5eead4"],
  droid: ["#f97316", "#fb923c"],
  cline: ["#c026d3", "#a855f7"],
  roo_code: ["#9333ea", "#c084fc"],
  goose: ["#84cc16", "#22c55e"],
};

function drawStar(
  c: CanvasRenderingContext2D,
  cx: number,
  cy: number,
  outer: number,
  inner: number,
  points: number,
  rot = -Math.PI / 2,
) {
  c.beginPath();
  for (let i = 0; i < points * 2; i++) {
    const r = i % 2 === 0 ? outer : inner;
    const a = rot + (i * Math.PI) / points;
    const x = cx + Math.cos(a) * r;
    const y = cy + Math.sin(a) * r;
    if (i === 0) c.moveTo(x, y);
    else c.lineTo(x, y);
  }
  c.closePath();
  c.fill();
}

function drawPolygon(
  c: CanvasRenderingContext2D,
  cx: number,
  cy: number,
  r: number,
  sides: number,
  rot = -Math.PI / 2,
) {
  c.beginPath();
  for (let i = 0; i < sides; i++) {
    const a = rot + (i * 2 * Math.PI) / sides;
    const x = cx + Math.cos(a) * r;
    const y = cy + Math.sin(a) * r;
    if (i === 0) c.moveTo(x, y);
    else c.lineTo(x, y);
  }
  c.closePath();
  c.fill();
}

function paintEmblem(
  c: CanvasRenderingContext2D,
  agent: AgentKind | string,
  light: boolean,
  accentColor?: string,
) {
  const pair = AGENT_COLORS[agent] ?? ["#64748b", "#94a3b8"];
  const grad = c.createLinearGradient(36, 36, 220, 220);
  if (accentColor) {
    grad.addColorStop(0, accentColor);
    grad.addColorStop(1, accentColor);
  } else if ((agent === "grok_cli" || agent === "grok_bot") && light) {
    grad.addColorStop(0, "#18181b");
    grad.addColorStop(1, "#3f3f46");
  } else {
    grad.addColorStop(0, pair[0]);
    grad.addColorStop(1, pair[1]);
  }
  c.fillStyle = grad;
  c.strokeStyle = grad;

  if (agent === "codex" || agent === "qwen") {
    drawStar(c, 128, 128, 102, 72, 6);
    return;
  }
  if (agent === "antigravity") {
    c.beginPath();
    c.moveTo(128, 28);
    c.quadraticCurveTo(186, 98, 214, 198);
    c.quadraticCurveTo(128, 162, 42, 198);
    c.quadraticCurveTo(70, 98, 128, 28);
    c.closePath();
    c.fill();
    return;
  }
  if (agent === "claude_code") {
    c.lineWidth = 28;
    c.lineCap = "round";
    for (let i = 0; i < 6; i++) {
      const a = (i * Math.PI) / 3;
      c.beginPath();
      c.moveTo(128 - Math.cos(a) * 84, 128 - Math.sin(a) * 84);
      c.lineTo(128 + Math.cos(a) * 84, 128 + Math.sin(a) * 84);
      c.stroke();
    }
    return;
  }
  if (agent === "gemini_cli") {
    drawStar(c, 128, 128, 104, 46, 4);
    return;
  }
  if (agent === "cursor") {
    drawPolygon(c, 128, 128, 100, 6);
    return;
  }
  if (agent === "kimi") {
    c.beginPath();
    c.arc(110, 144, 82, 0, Math.PI * 2);
    c.fill();
    c.fillStyle = "#38bdf8";
    drawStar(c, 214, 42, 24, 10, 4);
    return;
  }
  if (agent === "devin") {
    drawPolygon(c, 128, 128, 98, 4, 0);
    return;
  }
  if (agent === "trae" || agent === "trae_cn") {
    drawPolygon(c, 128, 128, 98, 5);
    return;
  }
  if (agent === "ark") {
    drawPolygon(c, 128, 128, 98, 6, 0);
    return;
  }
  // Rounded organic badge silhouette for all other agents
  c.beginPath();
  c.arc(128, 128, 92, 0, Math.PI * 2);
  c.fill();
}

export function getAgentArtwork(
  agent: AgentKind | string,
  light: boolean,
  accentColor?: string,
): HTMLCanvasElement {
  const key = `${agent}:${light ? "l" : "d"}:${accentColor ?? ""}`;
  const existing = cache.get(key);
  if (existing) return existing;
  if (cache.size >= 96) cache.clear();
  const canvas = document.createElement("canvas");
  canvas.width = 256;
  canvas.height = 256;
  const ctx = canvas.getContext("2d");
  if (ctx) paintEmblem(ctx, agent, light, accentColor);
  cache.set(key, canvas);
  return canvas;
}
