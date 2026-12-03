import type { AgentKind } from "../types";
import { extraBotSpecs } from "./bot-spec-extra";

export type Box = [number, number, number, number]; // x0, y0, x1, y1 in body radii
export type Point = [number, number];

export interface Fin {
  root: Point;
  angle: number;
  length: number;
  base: number;
  tip: number;
  sweep: number;
  hand: number;
}

export type Shape =
  | { kind: "circle" }
  | { kind: "outline"; keep: number; smooth: number }
  | { kind: "polygon"; sides: number; rotation: number; round: number }
  | { kind: "rect"; width: number; height: number; round: number; skew?: number }
  | { kind: "cat" }
  | { kind: "bob" };

export type Paint =
  | string
  | { colors: string[]; from: Point; to: Point }
  | { colors: string[]; center: Point; inner: number; outer: number };

export type Decor =
  | { kind: "blocks" | "soft"; boxes: Box[]; color: string; round?: number; follows?: boolean }
  | { kind: "notch"; points: Point[] }
  | { kind: "cut"; boxes: Box[] }
  | { kind: "line"; points: Point[]; width: number }
  | { kind: "fins"; fins: Fin[]; color: string }
  | { kind: "feelers"; lines: Point[][]; color: string; width: number };

export interface BotSpec {
  radius: number;
  center: Point;
  reach: number;
  shape: Shape;
  paint?: Paint;
  face: Point;
  eye: { height: number; width: number; round: number; spread: number; across?: number };
  eyeColor?: string;
  spin?: number;
  settle?: number;
  decor?: Decor[];
  ring?: { radiusX: number; radiusY: number; drop: number; tilt: number; width: number };
  patch?: { box: Box; round: number; paint: Paint };
  stroke?: string;
  pupil?: string;
  signAt?: Point;
  unpainted?: Box[];
  crossesEyes?: boolean;
  keeps?: Box;
  ownEyes?: Box[];
  limbs?: { arms: Box[]; legs: Box[]; pixel: number };
}

const BASIC: BotSpec = {
  radius: 0.36,
  center: [0.5, 0.5],
  reach: 1,
  shape: { kind: "circle" },
  face: [0, 0],
  eye: { height: 0.62, width: 0.25, round: 1, spread: 0.34 },
};

const spec = (
  value: Partial<Omit<BotSpec, "eye">> & { eye?: Partial<BotSpec["eye"]> },
): BotSpec => ({ ...BASIC, ...value, eye: { ...BASIC.eye, ...value.eye } });

const mono = (light: boolean, dark = "#f4f6fb") => (light ? "#1d1d22" : dark);
const eyeContrast = (light: boolean) => (light ? "#f8fafc" : "#0d0d12");

export function botSpecs(light: boolean): Record<string, BotSpec> {
  return {
    claude_code: spec({
      radius: 0.22,
      center: [0.5, 0.445],
      reach: 0.7,
      shape: { kind: "rect", width: 0.66, height: 0.44, round: 0.01 },
      paint: "#d97757",
      face: [0, -0.25],
      eye: { height: 0.64, width: 0.32, round: 0, across: 0.875 },
      eyeColor: "#141418",
      limbs: {
        arms: [[-2, 0, -1.5, 0.5], [1.5, 0, 2, 0.5]],
        legs: [[-1.25, 1, -1, 1.5], [-0.75, 1, -0.5, 1.5], [0.5, 1, 0.75, 1.5], [1, 1, 1.25, 1.5]],
        pixel: 0.5,
      },
    }),
    codex: spec({
      radius: 0.37,
      shape: { kind: "outline", keep: 0.9, smooth: 5 },
      paint: { from: [0.15, 0.1], to: [0.85, 0.9], colors: ["#10b981", "#34d399"] },
      eyeColor: "#0a1612",
      spin: 7,
      crossesEyes: true,
    }),
    antigravity: spec({
      reach: 0.75,
      shape: { kind: "outline", keep: 0.55, smooth: 14 },
      paint: { from: [0.2, 0.1], to: [0.85, 0.95], colors: ["#38bdf8", "#6366f1"] },
      eyeColor: "#081226",
      face: [0, -0.15],
      settle: 0.08,
    }),
    gemini_cli: spec({
      radius: 0.38,
      reach: 0.75,
      shape: { kind: "polygon", sides: 4, rotation: 45, round: 0.14 },
      paint: { from: [0.15, 0.15], to: [0.85, 0.85], colors: ["#60a5fa", "#818cf8", "#c084fc"] },
      eyeColor: "#0d1024",
      crossesEyes: true,
    }),
    deepseek: spec({
      face: [0, -0.14],
      paint: "#4d6bfe",
      eyeColor: "#0d1228",
      crossesEyes: true,
      decor: [
        {
          kind: "fins",
          color: "#3f5ae6",
          fins: [
            { root: [-0.5, 0.38], angle: 142, length: 0.7, base: 0.27, tip: 0.06, sweep: 0, hand: -1 },
            { root: [0.5, 0.38], angle: 38, length: 0.7, base: 0.27, tip: 0.06, sweep: 0, hand: 1 },
            { root: [-0.12, -0.7], angle: -100, length: 0.64, base: 0.34, tip: 0.15, sweep: 0.22, hand: 0 },
          ],
        },
        { kind: "soft", boxes: [[-0.86, 0.34, 0.86, 1.9]], color: "#c9d4ff", round: 1 },
      ],
    }),
    grok_cli: spec({
      radius: 0.33,
      reach: 0.55,
      paint: mono(light, "#e2e8f0"),
      eyeColor: eyeContrast(light),
      face: [0, -0.26],
      ring: { radiusX: 1.48, radiusY: 0.32, drop: 0.28, tilt: -20, width: 0.14 },
    }),
    grok_bot: spec({
      radius: 0.37,
      paint: light ? "#111318" : "#f1f5f9",
      crossesEyes: true,
      eye: { height: 0.78, width: 0.3 },
      eyeColor: eyeContrast(light),
    }),
    cursor: spec({
      radius: 0.4,
      reach: 0.7,
      shape: { kind: "polygon", sides: 6, rotation: -90, round: 0.07 },
      paint: { from: [0.15, 0.1], to: [0.85, 0.9], colors: light ? ["#0e7490", "#1e293b"] : ["#22d3ee", "#38bdf8"] },
      face: [-0.1, 0.14],
      decor: [{ kind: "notch", points: [[0.32, -0.954], [0.75, -0.704], [0.266, -0.361]] }],
      eyeColor: light ? "#f8fafc" : "#08202c",
    }),
    kimi: spec({
      radius: 0.33,
      center: [0.43, 0.56],
      shape: { kind: "outline", keep: 0.3, smooth: 20 },
      paint: { from: [0.15, 0.15], to: [0.85, 0.85], colors: ["#06b6d4", "#3b82f6"] },
      keeps: [0.74, 0.05, 0.96, 0.27],
      signAt: [0.44, 0.22],
      eyeColor: "#0a1524",
    }),
    qwen: spec({
      radius: 0.37,
      shape: { kind: "outline", keep: 0.55, smooth: 7 },
      paint: { from: [0.1, 0.1], to: [0.9, 0.9], colors: ["#6366f1", "#a855f7"] },
      eyeColor: "#ffffff",
      spin: 7,
      crossesEyes: true,
    }),
    copilot: spec({
      radius: 0.38,
      reach: 0.65,
      shape: { kind: "rect", width: 0.82, height: 0.58, round: 0.24 },
      paint: light ? "#1e293b" : "#e2e8f0",
      patch: {
        box: [-0.82, -0.45, 0.82, 0.55],
        round: 0.45,
        paint: { from: [0.1, 0.1], to: [0.9, 0.9], colors: ["#38bdf8", "#6366f1"] },
      },
      eye: { height: 0.58, width: 0.28, spread: 0.42 },
      eyeColor: "#ffffff",
      crossesEyes: true,
    }),
    ...extraBotSpecs(spec, light),
  };
}

const SPEC_ALIASES: Readonly<Record<string, string>> = {
  codebuddy_cn: "codebuddy",
  qoder_cn: "qoder",
  qoder_work: "qoder",
  trae_cn: "trae",
  minimax_code: "minimax",
  roo_code: "cline",
};

export function botSpecForAgent(
  agent: AgentKind | string,
  light: boolean,
  accentColor?: string,
): BotSpec {
  const table = botSpecs(light);
  const resolved = table[agent] ?? table[SPEC_ALIASES[agent] ?? ""];
  if (resolved) {
    return accentColor ? { ...resolved, paint: accentColor } : resolved;
  }
  return spec({
    paint: accentColor ?? (light ? "#334155" : "#64748b"),
    eyeColor: "#ffffff",
    crossesEyes: true,
  });
}
