import type { BotSpec, Paint } from "./bot-spec";

type Factory = (
  value: Partial<Omit<BotSpec, "eye">> & { eye?: Partial<BotSpec["eye"]> },
) => BotSpec;

function shell(spec: Factory, paint: Paint, shape: BotSpec["shape"], eye: string, decor?: BotSpec["decor"]): BotSpec {
  return spec({ paint, shape, eyeColor: eye, decor, reach: 0.62 });
}

/** Original silhouettes. Desktop, CLI and IDE outlines stay distinct inside a family. */
export function windowsBotSpecs(spec: Factory, light: boolean): Record<string, BotSpec> {
  const eye = light ? "#f8fafc" : "#0d0d12";
  const desk = { kind: "rect" as const, width: 0.92, height: 0.58, round: 0.08 };
  const cli = { kind: "rect" as const, width: 0.34, height: 0.86, round: 0.2 };
  const ide = { kind: "rect" as const, width: 0.86, height: 0.7, round: 0.04 };
  return {
    oh_my_pi: shell(spec, "#ec4899", cli, eye, [
      { kind: "line", points: [[-0.2, -1.1], [-0.55, -1.7]], width: 0.08 },
      { kind: "line", points: [[0.2, -1.1], [0.55, -1.7]], width: 0.08 },
    ]),
    "codex-desktop": shell(spec, "#10a37f", desk, eye),
    "codex-ide": shell(spec, "#0f766e", ide, eye),
    "claude-desktop": shell(spec, "#d97706", desk, eye),
    "antigravity-ide": shell(spec, "#38bdf8", ide, eye),
    "antigravity-cli": shell(spec, "#0284c7", cli, eye),
    "kimi-desktop": shell(spec, "#6366f1", desk, eye),
    kimi_work: shell(spec, "#818cf8", { kind: "polygon", sides: 3, rotation: -0.2, round: 0.2 }, eye),
    qwen_work: shell(spec, "#615ced", { kind: "rect", width: 0.7, height: 0.78, round: 0.04, skew: 0.18 }, eye),
    qwen_desktop: shell(spec, "#4f46e5", desk, eye),
    command_code: shell(spec, "#22c55e", cli, eye),
    prime_agent: shell(spec, "#f59e0b", { kind: "circle" }, eye, [
      { kind: "blocks", boxes: [[-1.15, -0.18, 1.15, 0.18]], color: "#fde68a" },
    ]),
    muse_code: shell(spec, "#e11d48", { kind: "cat" }, eye, [
      { kind: "feelers", lines: [[[0, -0.8], [0.4, -1.5]], [[0, -0.8], [-0.4, -1.5]]], color: "#fb7185", width: 0.08 },
    ]),
    manus: shell(spec, "#0f766e", { kind: "polygon", sides: 6, rotation: 0, round: 0.08 }, eye),
    step_code: shell(spec, "#7c3aed", { kind: "polygon", sides: 3, rotation: 0.4, round: 0.16 }, eye),
    perplexity: shell(spec, "#111827", { kind: "circle" }, "#f8fafc", [
      { kind: "blocks", boxes: [[-0.2, -1.2, 0.2, 1.2], [-1.2, -0.2, 1.2, 0.2]], color: "#38bdf8" },
    ]),
    gemini_desktop: shell(spec, "#6366f1", { kind: "circle" }, eye, [
      { kind: "blocks", boxes: [[0.35, -1.15, 0.85, -0.65]], color: "#c4b5fd" },
    ]),
    doubao_desktop: shell(spec, "#fb7185", { kind: "circle" }, eye),
  };
}
