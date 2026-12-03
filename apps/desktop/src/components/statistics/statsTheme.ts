const FALLBACK_PALETTE = [
  "#c084fc",
  "#60a5fa",
  "#2dd4bf",
  "#fb923c",
  "#f472b6",
  "#a3e635",
];

const AGENT_COLORS: Record<string, string> = {
  claude_code: "#d18b68",
  codex: "#10a37f",
  antigravity: "#8e75ff",
  gemini_cli: "#8e75ff",
  cursor: "#a4a4a9",
  deepseek: "#5366e9",
  glm: "#3b82f6",
  zcode: "#3b82f6",
  minimax: "#ec4899",
  minimax_code: "#ec4899",
  kimi: "#6366f1",
  copilot: "#a855f7",
  qwen: "#615ced",
  qoder: "#615ced",
  qoder_cn: "#615ced",
  qoder_work: "#8b5cf6",
  workbuddy: "#8b5cf6",
  codebuddy: "#8b5cf6",
  codebuddy_cn: "#a855f7",
  trae: "#2dd4bf",
  trae_cn: "#14b8a6",
  opencode: "#14b8a6",
  kilo: "#84cc16",
  mimo_code: "#f59e0b",
  teleagent: "#2dd4bf",
  openclaw: "#fb7185",
  hermes: "#fb923c",
  ark: "#fb923c",
  droid: "#f97316",
  devin: "#38bdf8",
  cline: "#e879f9",
  roo_code: "#c084fc",
  goose: "#a3e635",
  pi: "#e879f9",
  oh_my_pi: "#f472b6",
  grok_cli: "#94a3b8",
  grok_bot: "#94a3b8",
};

const HEAT_DARK = [
  "rgba(255,255,255,0.06)",
  "#0e4429",
  "#006d32",
  "#26a641",
  "#32d583",
];
const HEAT_LIGHT = [
  "rgba(0,0,0,0.06)",
  "#c2e7cb",
  "#7ccb92",
  "#3a9d57",
  "#1d6b35",
];

export function agentColor(id: string): string {
  const known = AGENT_COLORS[id];
  if (known) return known;
  let hash = 0;
  for (const ch of id) hash = ((hash << 5) - hash + ch.charCodeAt(0)) | 0;
  return FALLBACK_PALETTE[(hash >>> 0) % FALLBACK_PALETTE.length];
}

export function modelColor(id: string): string {
  let hash = 0;
  for (const ch of id) hash = ((hash << 5) - hash + ch.charCodeAt(0)) | 0;
  return FALLBACK_PALETTE[(hash >>> 0) % FALLBACK_PALETTE.length];
}

export function heatColor(level: number, light: boolean): string {
  const ramp = light ? HEAT_LIGHT : HEAT_DARK;
  return ramp[Math.max(0, Math.min(4, level))] ?? ramp[0];
}

/** Monotone cubic curve (Fritsch–Carlson) so sparklines never overshoot. */
export function smoothPath(points: [number, number][]): string {
  if (!points.length) return "";
  const start = `M${points[0][0].toFixed(2)},${points[0][1].toFixed(2)}`;
  if (points.length === 1) return start;
  const n = points.length;
  const secants: number[] = [];
  for (let i = 0; i < n - 1; i++) {
    const dx = points[i + 1][0] - points[i][0];
    secants.push(dx === 0 ? 0 : (points[i + 1][1] - points[i][1]) / dx);
  }
  const tangents = points.map((_, i) => {
    if (i === 0) return secants[0];
    if (i === n - 1) return secants[n - 2];
    const a = secants[i - 1];
    const b = secants[i];
    return a * b <= 0 ? 0 : (2 * a * b) / (a + b);
  });
  let path = start;
  for (let i = 0; i < n - 1; i++) {
    const [x0, y0] = points[i];
    const [x1, y1] = points[i + 1];
    const third = (x1 - x0) / 3;
    const c1x = (x0 + third).toFixed(2);
    const c1y = (y0 + tangents[i] * third).toFixed(2);
    const c2x = (x1 - third).toFixed(2);
    const c2y = (y1 - tangents[i + 1] * third).toFixed(2);
    path += ` C${c1x},${c1y} ${c2x},${c2y} ${x1.toFixed(2)},${y1.toFixed(2)}`;
  }
  return path;
}

/** Donut slice path (radians, clockwise from 12 o'clock). */
export function arcPath(
  cx: number,
  cy: number,
  outer: number,
  inner: number,
  start: number,
  end: number,
): string {
  const sweep = Math.min(end - start, Math.PI * 2 - 1e-5);
  const stop = start + sweep;
  const at = (r: number, a: number) =>
    `${(cx + r * Math.sin(a)).toFixed(2)},${(cy - r * Math.cos(a)).toFixed(2)}`;
  const large = sweep > Math.PI ? 1 : 0;
  return [
    `M${at(outer, start)}`,
    `A${outer},${outer} 0 ${large} 1 ${at(outer, stop)}`,
    `L${at(inner, stop)}`,
    `A${inner},${inner} 0 ${large} 0 ${at(inner, start)}`,
    "Z",
  ].join(" ");
}
