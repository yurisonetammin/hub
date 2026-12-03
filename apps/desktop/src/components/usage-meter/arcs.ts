import type { UsageStyle } from "../../types";

export type { UsageStyle };
export type RingStyle = Extract<UsageStyle, "rings" | "segments">;

export const USAGE_STYLES: readonly UsageStyle[] = [
  "rings",
  "segments",
  "bars",
  "numbers",
];

/** Maximum quota windows drawn inside a single concentric or segmented ring. */
export const MAX_USAGE_ITEMS = 4;

/** Shared HUD transition curve matching Agent HUD 0.7.1. */
export const USAGE_DURATION_S = 0.28;
export const USAGE_EASE: readonly [number, number, number, number] = [
  0.22, 1, 0.36, 1,
];

export function isRingStyle(style: UsageStyle): style is RingStyle {
  return style === "rings" || style === "segments";
}

export interface RingItem {
  percent: number | null;
  color: string;
}

export function itemShare(percent: number | null): number {
  if (percent == null || !Number.isFinite(percent)) return 0;
  return Math.max(0, Math.min(100, percent));
}

export function markTrack(light: boolean): string {
  return light ? "rgba(0, 0, 0, 0.10)" : "rgba(255, 255, 255, 0.14)";
}

/** One arc of a usage ring in degrees clockwise from 12 o'clock. */
export interface UsageArc {
  radius: number;
  width: number;
  start: number;
  end: number;
}

/** Geometry box for concentric or segmented usage rings. */
export interface RingSpec {
  size: number;
  width: number;
  hole: number;
  gap: number;
}

/** Segment spans for 2, 3, and 4 windows (clockwise from top). */
const SPANS: Record<number, [number, number][]> = {
  2: [
    [-90, 90],
    [90, 270],
  ],
  3: [
    [-60, 60],
    [60, 180],
    [180, 300],
  ],
  4: [
    [-90, 0],
    [0, 90],
    [90, 180],
    [180, 270],
  ],
};

/** Computes concentric rings (`rings`) or split segments (`segments`). */
export function usageArcs(
  style: RingStyle,
  count: number,
  spec: RingSpec,
): UsageArc[] {
  const n = Math.max(0, Math.min(MAX_USAGE_ITEMS, Math.floor(count)));
  if (!n) return [];
  const half = spec.size / 2;
  if (style === "rings") {
    const band = Math.max(0, (spec.size - spec.hole) / 2);
    const width = Math.min(spec.width, band / (n + (n - 1) * 0.5));
    return Array.from({ length: n }, (_, k) => ({
      radius: half - width / 2 - k * width * 1.5,
      width,
      start: 0,
      end: 360,
    }));
  }
  const width = spec.width;
  const radius = half - width / 2;
  if (n === 1) return [{ radius, width, start: 0, end: 360 }];
  const inset = ((spec.gap + width) / 2 / Math.max(1, radius)) * (180 / Math.PI);
  return SPANS[n].map(([start, end]) => ({
    radius,
    width,
    start: start + inset,
    end: end - inset,
  }));
}

const round = (n: number) => Math.round(n * 1000) / 1000;

/** SVG path for an arc clockwise from 12 o'clock around `center`. */
export function arcPath(
  center: number,
  arc: Pick<UsageArc, "radius">,
  start: number,
  end: number,
): string {
  const span = end - start;
  const r = arc.radius;
  if (span < 0.05 || r <= 0) return "";
  const at = (degrees: number) => {
    const rad = (degrees * Math.PI) / 180;
    return `${round(center + r * Math.sin(rad))} ${round(center - r * Math.cos(rad))}`;
  };
  if (span >= 359.95) {
    return `M${at(start)}A${round(r)} ${round(r)} 0 1 1 ${at(start + 180)}A${round(r)} ${round(r)} 0 1 1 ${at(start)}Z`;
  }
  return `M${at(start)}A${round(r)} ${round(r)} 0 ${span > 180 ? 1 : 0} 1 ${at(end)}`;
}

export function isWholeRing(arc: Pick<UsageArc, "start" | "end">): boolean {
  return arc.end - arc.start >= 359.9;
}

/** Ring box for a Simple HUD mark of diameter `size` and stroke `width`. */
export function simpleRingSpec(size: number, width: number): RingSpec {
  return {
    size,
    width,
    hole: size * 0.55,
    gap: Math.max(1, size * 0.068),
  };
}

/** Computes inner logo diameter that stays clear of the innermost ring. */
export function simpleLogoSize(size: number, arcs: UsageArc[]): number {
  const inner = arcs.at(-1);
  if (!inner) return Math.round(size * 0.56);
  return Math.max(
    10,
    Math.min(size * 0.56, 2 * (inner.radius - inner.width / 2 - size / 22)),
  );
}
