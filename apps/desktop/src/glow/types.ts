export type GlowStyle =
  | "blur"
  | "dots"
  | "ascii"
  | "blocks"
  | "braille"
  | "binary";

export type GlowEffect =
  | "breathe"
  | "flow"
  | "scan"
  | "ripple"
  | "shimmer"
  | "boot";

export type PulseOrigin = "left" | "right" | "top" | "bottom" | "center";

export type GlowEdge = "left" | "right" | "top" | "bottom" | "notch" | "card";

export const GLOW_STYLES: readonly GlowStyle[] = [
  "blur",
  "dots",
  "ascii",
  "blocks",
  "braille",
  "binary",
] as const;

export const GLOW_EFFECTS: readonly GlowEffect[] = [
  "breathe",
  "flow",
  "scan",
  "ripple",
  "shimmer",
  "boot",
] as const;

export const STYLE_INDEX: Record<GlowStyle, number> = {
  blur: 0,
  dots: 1,
  ascii: 2,
  blocks: 3,
  braille: 4,
  binary: 5,
};

export const EFFECT_INDEX: Record<GlowEffect, number> = {
  breathe: 0,
  flow: 1,
  scan: 2,
  ripple: 3,
  shimmer: 4,
  boot: 5,
};

export const EDGE_INDEX: Record<GlowEdge, number> = {
  card: 0,
  top: 1,
  bottom: 2,
  left: 3,
  right: 4,
  notch: 5,
};

export const ORIGIN_INDEX: Record<PulseOrigin, number> = {
  left: 0,
  right: 1,
  top: 2,
  bottom: 3,
  center: 4,
};

export interface HUDGlowProps {
  style: GlowStyle;
  effect: GlowEffect;
  color: string;
  secondaryColor?: string;
  intensity?: number; // 0..1
  active: boolean;
  reducedMotion?: boolean;
  pulseSeq?: number;
  pulseOrigin?: PulseOrigin;
  pulseColor?: string;
  edge?: GlowEdge;
  radius?: number;
  className?: string;
  /** Optional multi-stop palette (up to 4 colors). Overrides color/secondaryColor when non-empty. */
  colors?: readonly string[];
  /** Optional cycle period override in seconds. */
  periodSeconds?: number;
  /** Outward halo margin in CSS px (default 18). */
  padding?: number;
  /** Grid cell pitch in CSS px for dots/ascii/blocks/braille/binary (default 7). */
  pitch?: number;
}

export interface GlowFrameParams {
  style: GlowStyle;
  effect: GlowEffect;
  edge: GlowEdge;
  colors: readonly [string, string, string, string];
  stopCount: number;
  intensity: number;
  radius: number;
  padding: number;
  pitch: number;
  periodSeconds: number;
  clock: number;
  /** Normalized arrival pulse progress (0..1), or -1 when idle. */
  pulseProgress: number;
  pulseOrigin: PulseOrigin;
  pulseColor: string;
  /** Whether continuous motion is active (false renders resting peak frame). */
  animating: boolean;
}

export interface ArrivalPulseResult {
  pulseSeq: number;
  pulseColor: string;
  pulseOrigin: PulseOrigin;
}
