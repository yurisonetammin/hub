import { useEffect, useState } from "react";
import type { GlowEdge, GlowEffect, GlowStyle } from "./types";

/** Duration of the directional arrival pulse light wave in milliseconds. */
export const ARRIVAL_PULSE_DURATION_MS = 1200;

/** Duration of a one-shot boot intro sweep when idle (milliseconds). */
export const BOOT_SWEEP_DURATION_MS = 2200;

/** Default active and idle effect periods in seconds. */
export const DEFAULT_ACTIVE_PERIOD_S = 2.6;
export const DEFAULT_IDLE_PERIOD_S = 6.0;

/**
 * Nominal adaptive frame-rate cadence (8..24 fps) scaled inversely with effect period,
 * matching GlowAnimator's power-saving budget.
 */
export function glowFrameRate(periodSeconds: number): number {
  return Math.floor(
    Math.min(24, Math.max(8, 72 / Math.max(0.5, periodSeconds))),
  );
}

export interface RenderPlan {
  /** Whether a requestAnimationFrame loop should run. */
  shouldRunLoop: boolean;
  /** Target frames per second for the rAF pacer (0 when loop is stopped). */
  targetFps: number;
  /** True when blur + breathe can offload opacity breathing to CSS compositor with zero rAF. */
  useCssBreath: boolean;
}

export function resolveRenderPlan(opts: {
  style: GlowStyle;
  effect: GlowEffect;
  active: boolean;
  pulseActive: boolean;
  bootActive?: boolean;
  reducedMotion: boolean;
  documentHidden: boolean;
  periodSeconds: number;
}): RenderPlan {
  if (opts.documentHidden || opts.reducedMotion) {
    return { shouldRunLoop: false, targetFps: 0, useCssBreath: false };
  }
  if (opts.pulseActive) {
    // High cadence during the 1.2s directional wave sweep, then auto-sleeps.
    return { shouldRunLoop: true, targetFps: 45, useCssBreath: false };
  }
  if (opts.bootActive) {
    return {
      shouldRunLoop: true,
      targetFps: glowFrameRate(opts.periodSeconds),
      useCssBreath: false,
    };
  }
  if (!opts.active) {
    return { shouldRunLoop: false, targetFps: 0, useCssBreath: false };
  }
  // Soft blur breathing can run purely on the compositor with zero JS/GPU frame loop.
  if (opts.style === "blur" && opts.effect === "breathe") {
    return { shouldRunLoop: false, targetFps: 0, useCssBreath: true };
  }
  return {
    shouldRunLoop: true,
    targetFps: glowFrameRate(opts.periodSeconds),
    useCssBreath: false,
  };
}

export interface EdgeBoxGeometry {
  bleedTop: number;
  bleedRight: number;
  bleedBottom: number;
  bleedLeft: number;
}

/**
 * Computes outward bleed margins around the parent silhouette.
 * Attached screen edges do not bleed off-screen (0 px on the docked side).
 */
export function computeEdgeBleed(edge: GlowEdge, padding: number): EdgeBoxGeometry {
  const p = Math.max(0, Math.round(padding));
  switch (edge) {
    case "top":
    case "notch":
      return { bleedTop: 0, bleedRight: p, bleedBottom: p, bleedLeft: p };
    case "bottom":
      return { bleedTop: p, bleedRight: p, bleedBottom: 0, bleedLeft: p };
    case "left":
      return { bleedTop: p, bleedRight: p, bleedBottom: p, bleedLeft: 0 };
    case "right":
      return { bleedTop: p, bleedRight: 0, bleedBottom: p, bleedLeft: p };
    case "card":
    default:
      return { bleedTop: p, bleedRight: p, bleedBottom: p, bleedLeft: p };
  }
}

/** Tracks `document.hidden` so glow loops suspend immediately when hidden or minimized. */
export function useDocumentHidden(): boolean {
  const [hidden, setHidden] = useState<boolean>(() =>
    typeof document !== "undefined" ? document.hidden : false,
  );

  useEffect(() => {
    if (typeof document === "undefined") return;
    const onVisibility = () => setHidden(document.hidden);
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, []);

  return hidden;
}
