// Extended BotSpec definitions for secondary AgentKind families.
import type { BotSpec, Paint } from "./bot-spec";
import { windowsBotSpecs } from "./bot-spec-windows";

type SpecFactory = (
  value: Partial<Omit<BotSpec, "eye">> & { eye?: Partial<BotSpec["eye"]> },
) => BotSpec;

const catSpec = (spec: SpecFactory, head: string, face: Paint): BotSpec =>
  spec({
    center: [0.5, 0.55],
    reach: 0.5,
    shape: { kind: "cat" },
    paint: head,
    face: [0, 0.2],
    eye: { height: 0.84, width: 0.36 },
    eyeColor: "#ffffff",
    patch: { box: [-0.9, -0.52, 0.9, 1.3], round: 0.5, paint: face },
    crossesEyes: true,
  });

const terminalSpec = (
  spec: SpecFactory,
  body: string,
  trim: string,
  eyeColor: string,
): BotSpec =>
  spec({
    reach: 0.52,
    shape: { kind: "rect", width: 0.68, height: 0.66, round: 0.06 },
    paint: body,
    face: [0, -0.02],
    eye: { height: 0.42, width: 0.24, round: 0.14 },
    eyeColor,
    decor: [
      {
        kind: "blocks",
        boxes: [
          [-1, -1.06, 1, -0.56],
          [-1, -0.56, -0.62, -0.36],
          [-0.24, -0.56, 0.16, -0.42],
          [0.58, -0.56, 1, -0.3],
        ],
        color: trim,
      },
      { kind: "blocks", boxes: [[-0.58, 0.36, 0.58, 0.58]], color: trim, follows: true },
    ],
  });

export function extraBotSpecs(
  spec: SpecFactory,
  light: boolean,
): Record<string, BotSpec> {
  const mono = light ? "#1d1d22" : "#f4f6fb";
  const eyeContrast = light ? "#f8fafc" : "#0d0d12";

  return {
    opencode: terminalSpec(spec, light ? "#1f2428" : "#e2f5f2", light ? "#5eead4" : "#14b8a6", light ? "#f8fafc" : "#0f172a"),
    kilo: terminalSpec(spec, light ? "#242c1a" : "#ecfccb", light ? "#a3e635" : "#65a30d", light ? "#f8fafc" : "#1a2e05"),
    mimo_code: terminalSpec(spec, light ? "#2c2214" : "#fef3c7", light ? "#fbbf24" : "#d97706", light ? "#f8fafc" : "#291803"),
    teleagent: terminalSpec(spec, light ? "#162a2c" : "#ccfbf1", light ? "#2dd4bf" : "#0d9488", light ? "#f8fafc" : "#0d2626"),
    glm: spec({
      shape: { kind: "rect", width: 0.74, height: 0.74, round: 0.16 },
      paint: "#2563eb",
      eyeColor: "#ffffff",
      stroke: light ? "#1e3a8a" : "#bfdbfe",
    }),
    pi: spec({
      center: [0.5, 0.33],
      reach: 0.35,
      shape: { kind: "rect", width: 0.88, height: 0.3, round: 0.04 },
      paint: "#d946ef",
      eye: { height: 0.32, width: 0.28, round: 0.1 },
      eyeColor: "#ffffff",
      decor: [{ kind: "blocks", boxes: [[-0.78, 0.36, -0.3, 1.48], [0.3, 0.36, 0.78, 1.48]], color: "#e879f9" }],
    }),
    oh_my_pi: spec({
      center: [0.5, 0.33],
      reach: 0.35,
      shape: { kind: "rect", width: 0.88, height: 0.3, round: 0.04 },
      paint: "#ec4899",
      eye: { height: 0.32, width: 0.28, round: 0.1 },
      eyeColor: "#ffffff",
      decor: [{ kind: "blocks", boxes: [[-0.78, 0.36, -0.3, 1.48], [0.3, 0.36, 0.78, 1.48]], color: "#f472b6" }],
    }),
    hermes: spec({
      crossesEyes: true,
      radius: 0.35,
      reach: 0.55,
      paint: "#fb923c",
      face: [0, 0.22],
      eye: { height: 0.7, width: 0.3, spread: 0.44 },
      eyeColor: "#1c1209",
      decor: [{
        kind: "soft",
        boxes: [[-1.1, -1.25, -0.2, -0.22], [-0.44, -1.3, 0.44, -0.3], [0.2, -1.25, 1.1, -0.22]],
        color: "#fed7aa",
        round: 1,
      }],
    }),
    zcode: spec({
      reach: 0.78,
      shape: { kind: "rect", width: 0.66, height: 0.64, skew: 0.2, round: 0.06 },
      paint: "#3b82f6",
      eyeColor: "#ffffff",
    }),
    devin: spec({
      reach: 0.6,
      shape: { kind: "polygon", sides: 4, rotation: 0, round: 0.1 },
      paint: "#22d3ee",
      eye: { across: 0.42 },
      eyeColor: "#08202c",
    }),
    openclaw: spec({
      crossesEyes: true,
      center: [0.5, 0.54],
      reach: 0.7,
      paint: { from: [0.2, 0.1], to: [0.85, 0.95], colors: ["#ee4747", "#c22e2e"] },
      face: [0, 0.06],
      eye: { height: 0.48, width: 0.44, spread: 0.46 },
      eyeColor: "#090d16",
      decor: [{
        kind: "feelers",
        lines: [[[-0.24, -0.9], [-0.34, -1.14], [-0.54, -1.22]], [[0.24, -0.9], [0.34, -1.14], [0.54, -1.22]]],
        color: "#f43f5e",
        width: 0.11,
      }],
    }),
    codebuddy: catSpec(spec, mono, { from: [0.2, 0.2], to: [0.85, 1], colors: ["#5570da", "#4587c1", "#369dab"] }),
    workbuddy: catSpec(spec, light ? "#1b2622" : "#eafaf6", { from: [0.5, 0.55], to: [0.5, 1], colors: ["#00cd8c", "#7dd76d"] }),
    qoder: spec({
      crossesEyes: true,
      reach: 0.55,
      paint: light ? "#181b24" : "#f1f5f9",
      face: [0, -0.22],
      eye: { height: 0.7, width: 0.3, spread: 0.42 },
      eyeColor: eyeContrast,
      decor: [
        { kind: "soft", boxes: [[-1.2, -0.3, 1.2, 1.2]], color: "#28d858", round: 0 },
        { kind: "soft", boxes: [[-1.4, -1.7, 1.4, 0.45]], color: "#5be584", round: 1 },
        { kind: "soft", boxes: [[-1.4, -1.7, 1.4, 0.34]], color: light ? "#181b24" : "#f1f5f9", round: 1 },
      ],
    }),
    trae: spec({
      radius: 0.38,
      reach: 0.7,
      shape: { kind: "polygon", sides: 5, rotation: -90, round: 0.08 },
      paint: { from: [0.1, 0.1], to: [0.9, 0.9], colors: ["#10b981", "#14b8a6"] },
      eyeColor: "#062118",
      crossesEyes: true,
    }),
    minimax: spec({
      radius: 0.36,
      reach: 0.7,
      shape: { kind: "bob" },
      paint: { from: [0.15, 0.1], to: [0.85, 0.9], colors: ["#fb7185", "#e879f9"] },
      eyeColor: "#1f0918",
      crossesEyes: true,
    }),
    ark: spec({
      radius: 0.38,
      reach: 0.7,
      shape: { kind: "polygon", sides: 6, rotation: 0, round: 0.08 },
      paint: { from: [0.15, 0.1], to: [0.85, 0.9], colors: ["#f97316", "#facc15"] },
      eyeColor: "#241103",
    }),
    droid: spec({
      radius: 0.36,
      reach: 0.7,
      paint: { from: [0.15, 0.1], to: [0.85, 0.9], colors: ["#f97316", "#fb923c"] },
      eyeColor: "#1f0e04",
      decor: [{
        kind: "feelers",
        lines: [[[-0.3, -0.9], [-0.45, -1.25]], [[0.3, -0.9], [0.45, -1.25]]],
        color: "#fdba74",
        width: 0.12,
      }],
    }),
    cline: spec({
      radius: 0.36,
      reach: 0.7,
      shape: { kind: "rect", width: 0.72, height: 0.68, round: 0.2 },
      paint: { from: [0.1, 0.1], to: [0.9, 0.9], colors: ["#c026d3", "#a855f7"] },
      eyeColor: "#ffffff",
      crossesEyes: true,
    }),
    goose: spec({
      radius: 0.36,
      reach: 0.7,
      shape: { kind: "bob" },
      paint: { from: [0.1, 0.1], to: [0.9, 0.9], colors: ["#84cc16", "#22c55e"] },
      eyeColor: "#0e1f06",
      crossesEyes: true,
    }),
    ...windowsBotSpecs(spec, light),
  };
}
