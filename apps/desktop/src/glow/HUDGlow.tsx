import { useEffect, useMemo, useRef, useState } from "react";
import { resolveGradientStops } from "./colorUtils";
import {
  ARRIVAL_PULSE_DURATION_MS,
  BOOT_SWEEP_DURATION_MS,
  DEFAULT_ACTIVE_PERIOD_S,
  DEFAULT_IDLE_PERIOD_S,
  computeEdgeBleed,
  resolveRenderPlan,
  useDocumentHidden,
} from "./glowFrameRate";
import { GpuRim } from "./GpuRim";
import { StaticRim, type RimRendererHandle } from "./StaticRim";
import {
  GLOW_EFFECTS,
  GLOW_STYLES,
  type GlowEffect,
  type GlowFrameParams,
  type GlowStyle,
  type HUDGlowProps,
} from "./types";
import { getNavigatorGpu } from "./webgpuTypes";

export { GLOW_EFFECTS, GLOW_STYLES };
export type { GlowEffect, GlowStyle, HUDGlowProps };

/**
 * WebGPU-accelerated Edge Glow Engine with full Canvas 2D fallback.
 * Supports all 6 styles × 6 effects, directional arrival pulse flash,
 * reduced-motion static rendering, and automatic rAF shutdown when idle/hidden.
 */
export function HUDGlow({
  style,
  effect,
  color,
  secondaryColor,
  intensity = 0.85,
  active,
  reducedMotion = false,
  pulseSeq = 0,
  pulseOrigin = "center",
  pulseColor,
  edge = "card",
  radius = 16,
  className,
  colors,
  periodSeconds,
  padding = 18,
  pitch = 7,
}: HUDGlowProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const breathLayerRef = useRef<HTMLDivElement>(null);
  const gpuHandleRef = useRef<RimRendererHandle>(null);
  const cpuHandleRef = useRef<RimRendererHandle>(null);

  const documentHidden = useDocumentHidden();
  const [boxSize, setBoxSize] = useState({ width: 0, height: 0 });
  const [gpuAvailable, setGpuAvailable] = useState<boolean>(
    () => getNavigatorGpu() !== null,
  );
  const [gpuReady, setGpuReady] = useState(false);

  // Arrival pulse + one-shot boot sweep state: wakes loop briefly even if `active === false`.
  const prevPulseSeqRef = useRef(pulseSeq);
  const pulseStartRef = useRef<number | null>(null);
  const [pulseActive, setPulseActive] = useState(false);
  const bootStartRef = useRef<number | null>(null);
  const [bootActive, setBootActive] = useState(false);

  useEffect(() => {
    if (pulseSeq > 0 && pulseSeq !== prevPulseSeqRef.current) {
      prevPulseSeqRef.current = pulseSeq;
      if (reducedMotion) {
        // Gentle compositor flash without rAF sweep under reduced motion.
        const el = breathLayerRef.current;
        if (el && typeof el.animate === "function") {
          el.animate(
            [{ opacity: 1 }, { opacity: 0.45, offset: 0.3 }, { opacity: 1 }],
            { duration: 900, easing: "ease-out" },
          );
        }
      } else {
        pulseStartRef.current = performance.now();
        setPulseActive(true);
      }
    } else {
      prevPulseSeqRef.current = pulseSeq;
    }
  }, [pulseSeq, reducedMotion]);

  // Reset shader clock on effect change; run one-shot boot intro if switching to `boot`.
  const clockStartRef = useRef(performance.now());
  useEffect(() => {
    clockStartRef.current = performance.now();
    if (effect === "boot" && !reducedMotion) {
      bootStartRef.current = performance.now();
      setBootActive(true);
    } else {
      bootStartRef.current = null;
      setBootActive(false);
    }
  }, [effect, reducedMotion]);

  // Measure the bleed host box once and on resize.
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const update = (w: number, h: number) => {
      const rw = Math.round(w);
      const rh = Math.round(h);
      setBoxSize((prev) =>
        prev.width === rw && prev.height === rh ? prev : { width: rw, height: rh },
      );
    };
    update(el.clientWidth, el.clientHeight);
    const observer = new ResizeObserver(([entry]) => {
      if (entry) update(entry.contentRect.width, entry.contentRect.height);
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const resolvedPeriod =
    periodSeconds ?? (active ? DEFAULT_ACTIVE_PERIOD_S : DEFAULT_IDLE_PERIOD_S);

  const plan = resolveRenderPlan({
    style,
    effect,
    active,
    pulseActive,
    bootActive,
    reducedMotion,
    documentHidden,
    periodSeconds: resolvedPeriod,
  });

  const { stops, stopCount } = useMemo(
    () => resolveGradientStops(color, secondaryColor, colors),
    [color, secondaryColor, colors],
  );

  const effectivePulseColor = pulseColor || color;

  const baseParams = useMemo<GlowFrameParams>(
    () => ({
      style,
      effect,
      edge,
      colors: stops,
      stopCount,
      intensity: Math.max(0, Math.min(1, intensity)),
      radius,
      padding,
      pitch,
      periodSeconds: resolvedPeriod,
      clock: 0,
      pulseProgress: -1,
      pulseOrigin,
      pulseColor: effectivePulseColor,
      animating: plan.shouldRunLoop && (active || bootActive),
    }),
    [
      style,
      effect,
      edge,
      stops,
      stopCount,
      intensity,
      radius,
      padding,
      pitch,
      resolvedPeriod,
      pulseOrigin,
      effectivePulseColor,
      plan.shouldRunLoop,
      active,
      bootActive,
    ],
  );

  const baseParamsRef = useRef(baseParams);
  baseParamsRef.current = baseParams;
  const useGpuNow = gpuAvailable && !reducedMotion;
  const useGpuRef = useRef(useGpuNow && gpuReady);
  useGpuRef.current = useGpuNow && gpuReady;

  useEffect(() => {
    if (!useGpuNow && gpuReady) setGpuReady(false);
  }, [useGpuNow, gpuReady]);

  // Zero-rAF compositor breathing when style === "blur" && effect === "breathe".
  useEffect(() => {
    const el = breathLayerRef.current;
    if (!el || !plan.useCssBreath || typeof el.animate !== "function") return;
    const anim = el.animate([{ opacity: 1 }, { opacity: 0.48 }], {
      duration: Math.max(250, resolvedPeriod * 500),
      direction: "alternate",
      iterations: Infinity,
      easing: "ease-in-out",
    });
    return () => anim.cancel();
  }, [plan.useCssBreath, resolvedPeriod]);

  // Power-saving paced requestAnimationFrame loop:
  // Completely stopped when active === false (and no pulse/boot), hidden, reducedMotion, or CSS-breath.
  useEffect(() => {
    if (!plan.shouldRunLoop || plan.targetFps <= 0) return;

    let rafId = 0;
    let lastDraw = 0;
    const minInterval = 1000 / plan.targetFps;

    const tick = (now: number) => {
      if (now - lastDraw >= minInterval) {
        lastDraw = now;
        const pStart = pulseStartRef.current;
        let pulseProgress = -1;
        let pulseFinished = false;

        if (pStart !== null) {
          const elapsed = now - pStart;
          if (elapsed >= ARRIVAL_PULSE_DURATION_MS) {
            pulseStartRef.current = null;
            pulseProgress = -1;
            pulseFinished = true;
          } else {
            pulseProgress = Math.max(0, Math.min(1, elapsed / ARRIVAL_PULSE_DURATION_MS));
          }
        }

        let bootFinished = false;
        const bStart = bootStartRef.current;
        if (bStart !== null && now - bStart >= BOOT_SWEEP_DURATION_MS) {
          bootStartRef.current = null;
          bootFinished = true;
        }

        const stillBooting = bootStartRef.current !== null;
        const frame: GlowFrameParams = {
          ...baseParamsRef.current,
          clock: (now - clockStartRef.current) / 1000,
          pulseProgress,
          animating: active || stillBooting,
        };

        const handle = useGpuRef.current ? gpuHandleRef.current : cpuHandleRef.current;
        handle?.draw(frame);

        if (pulseFinished) setPulseActive(false);
        if (bootFinished) setBootActive(false);
        if (!active && pulseStartRef.current === null && bootStartRef.current === null) {
          return; // Stop rAF loop immediately once transient pulse/boot finishes.
        }
      }
      rafId = requestAnimationFrame(tick);
    };

    rafId = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafId);
  }, [plan.shouldRunLoop, plan.targetFps, active]);

  const bleed = computeEdgeBleed(edge, padding);

  return (
    <div
      ref={containerRef}
      aria-hidden="true"
      data-hud-glow-style={style}
      data-hud-glow-effect={effect}
      data-hud-glow-backend={useGpuNow && gpuReady ? "webgpu" : "canvas2d"}
      className={className}
      style={{
        position: "absolute",
        top: -bleed.bleedTop,
        right: -bleed.bleedRight,
        bottom: -bleed.bleedBottom,
        left: -bleed.bleedLeft,
        pointerEvents: "none",
      }}
    >
      <div
        ref={breathLayerRef}
        style={{
          position: "absolute",
          inset: 0,
          pointerEvents: "none",
        }}
      >
        {(!useGpuNow || !gpuReady) && (
          <StaticRim
            ref={cpuHandleRef}
            params={baseParams}
            boxWidth={boxSize.width}
            boxHeight={boxSize.height}
            hidden={useGpuNow && gpuReady}
          />
        )}
        {useGpuNow && (
          <GpuRim
            ref={gpuHandleRef}
            params={baseParams}
            shown={gpuReady}
            onReady={() => setGpuReady(true)}
            onUnavailable={() => {
              setGpuReady(false);
              setGpuAvailable(false);
            }}
          />
        )}
      </div>
    </div>
  );
}
