import { EDGE_INDEX, ORIGIN_INDEX, type GlowEdge, type PulseOrigin } from "./types";

/** 4x4 Bayer ordered dithering matrix for crisp dots/blocks/braille/ascii/binary gradients. */
export const BAYER_4X4 = [
  0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5,
] as const;

/** Local 5x7 bitmap glyph masks for ".:-=+*#%@01" (zero external font dependencies). */
export const GLYPH_LO = [
  134217728, 138416256, 1015808, 32537600, 139432064, 720353952, 2515893578,
  438440307, 2212165166, 2738546222, 2286031044,
] as const;

export const GLYPH_HI = [1, 0, 0, 0, 0, 0, 2, 3, 3, 3, 3] as const;

export function clamp(v: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, v));
}

export function fract(v: number): number {
  return v - Math.floor(v);
}

export function smoothstep(edge0: number, edge1: number, x: number): number {
  const t = clamp((x - edge0) / Math.max(1e-6, edge1 - edge0), 0, 1);
  return t * t * (3 - 2 * t);
}

export function hashCell(cx: number, cy: number, stepVal: number): number {
  return fract(Math.sin(cx * 12.9898 + cy * 78.233 + stepVal * 37.719) * 43758.5453);
}

function attachedDistance(px: number, py: number, w: number, h: number, r: number): number {
  if (py < 0) return -1;
  if (py < h - r) return Math.max(-px, px - w);
  const cx = clamp(px, r, w - r);
  return Math.hypot(px - cx, Math.max(py - h + r, 0)) - r;
}

/** Exact signed distance outside the HUD silhouette for all 6 edge modes (mirrors WGSL). */
export function contourDistance(
  px: number,
  py: number,
  sw: number,
  sh: number,
  corner: number,
  edge: GlowEdge,
): number {
  const mode = EDGE_INDEX[edge];
  const r = Math.min(corner, sw * 0.5, sh * 0.5);
  if (mode === 0) {
    const qx = Math.abs(px - sw * 0.5) - sw * 0.5 + r;
    const qy = Math.abs(py - sh * 0.5) - sh * 0.5 + r;
    return Math.hypot(Math.max(0, qx), Math.max(0, qy)) + Math.min(Math.max(qx, qy), 0) - r;
  }
  if (mode === 1 || mode === 5) return attachedDistance(px, py, sw, sh, r);
  if (mode === 2) return attachedDistance(px, sh - py, sw, sh, r);
  if (mode === 3) return attachedDistance(py, px, sh, sw, r);
  return attachedDistance(py, sw - px, sh, sw, r);
}

/** Returns true if a pixel lies inside the concave top shoulder cutout of a notch silhouette. */
export function insideNotchShoulder(
  px: number,
  py: number,
  sw: number,
  sh: number,
  shoulder: number,
): boolean {
  const lip = Math.min(shoulder, sh * 0.5);
  if (lip <= 0 || py < 0 || py >= lip) return false;
  const outside = lip * Math.pow(1 - Math.sqrt(py / lip), 2);
  return px >= -outside && px <= sw + outside;
}

export interface EffectEval {
  gain: number;
  location: number;
  sheen: number;
  jitter: number;
  noiseStep: number;
}

/** Evaluates all 6 dynamic motion effects for a sample point (mirrors WGSL shader 1:1). */
export function evaluateEffect(
  effectIndex: number,
  animating: boolean,
  phase: number,
  dist: number,
  pitch: number,
  axisCoord: number,
  axisSpan: number,
  cellX: number,
  cellY: number,
  maxReach: number,
  depth: number,
): EffectEval {
  let location = clamp(axisCoord / axisSpan, 0, 1);
  let gain = 1;
  let sheen = 0;
  let jitter = 0;
  const noiseStep = Math.floor(phase * (effectIndex === 5 ? 35.2 : 24.0));

  if (!animating) {
    return { gain, location, sheen, jitter, noiseStep };
  }

  if (effectIndex === 0) {
    // breathe
    gain = 1 - depth * (0.5 - 0.5 * Math.cos(Math.PI * 2 * phase));
  } else if (effectIndex === 1) {
    // flow
    location = 1 - Math.abs(2 * fract(location * 0.5 + phase) - 1);
    const offset = (axisCoord / axisSpan - (fract(phase) * 1.5 - 0.25)) / 0.25;
    const c = Math.cos(clamp(offset, -1, 1) * (Math.PI / 2));
    sheen = c * c * 0.45;
  } else if (effectIndex === 2) {
    // scan
    const spanPad = 12 * pitch;
    const center = fract(phase) * (axisSpan + spanPad) - spanPad * 0.5;
    const offset = (axisCoord - center) / Math.max(10, 3 * pitch);
    gain = 0.48 + 0.72 * Math.exp(-offset * offset);
  } else if (effectIndex === 3) {
    // ripple
    gain =
      0.52 +
      0.48 *
        (0.5 +
          0.5 *
            Math.sin(Math.PI * 2 * (dist / Math.max(4, 2.8 * pitch) - phase)));
  } else if (effectIndex === 4) {
    // shimmer
    const n = hashCell(cellX, cellY, noiseStep);
    const flash = hashCell(cellX, cellY, noiseStep + 53);
    gain = flash < 0.12 ? 1.25 : 0.5 + 0.32 * n;
    if (hashCell(cellX, cellY, noiseStep + 101) < 0.1) jitter = 2;
  } else {
    // boot
    const boot = fract(phase) * 4.4;
    if (boot < 2.2) {
      const front = (boot / 2.2) * maxReach;
      gain = dist < front ? 1 : 0;
      if (Math.abs(dist - front) < 0.9 * pitch) jitter = 9;
    } else if (boot >= 3.6) {
      gain = 1 - (boot - 3.6) / 0.8;
    }
  }

  return { gain, location, sheen, jitter, noiseStep };
}

/** Evaluates directional arrival pulse wave sweeping from pulseOrigin with exponential decay. */
export function evaluatePulseWave(
  uvX: number,
  uvY: number,
  pulseProgress: number,
  pulseOrigin: PulseOrigin,
): { boost: number; mixAmount: number } {
  if (pulseProgress < 0 || pulseProgress > 1) return { boost: 0, mixAmount: 0 };
  const idx = ORIGIN_INDEX[pulseOrigin];
  let dirCoord = uvX;
  if (idx === 1) dirCoord = 1 - uvX;
  else if (idx === 2) dirCoord = uvY;
  else if (idx === 3) dirCoord = 1 - uvY;
  else if (idx === 4) dirCoord = Math.hypot(uvX - 0.5, uvY - 0.5) * Math.SQRT2;

  const front = pulseProgress * 1.35 - 0.15;
  const distFromFront = (dirCoord - front) / 0.22;
  const wave = Math.exp(-distFromFront * distFromFront);
  const decay =
    smoothstep(0, 0.08, pulseProgress) *
    Math.exp(-2.8 * pulseProgress) *
    (1 - smoothstep(0.86, 1, pulseProgress));
  const boost = wave * decay;
  return { boost, mixAmount: clamp(boost * 1.15, 0, 0.9) };
}
