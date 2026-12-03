import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";
import { parseCssColor } from "./colorUtils";
import {
  BAYER_4X4,
  GLYPH_HI,
  GLYPH_LO,
  clamp,
  contourDistance,
  evaluateEffect,
  evaluatePulseWave,
  hashCell,
  insideNotchShoulder,
  smoothstep,
} from "./contourMath";
import { computeEdgeBleed } from "./glowFrameRate";
import { EFFECT_INDEX, STYLE_INDEX, type GlowFrameParams } from "./types";

export interface RimRendererHandle {
  draw(params: GlowFrameParams): void;
}

interface StaticRimProps {
  params: GlowFrameParams;
  boxWidth: number;
  boxHeight: number;
  hidden?: boolean;
}

function renderCanvas2DFrame(
  canvas: HTMLCanvasElement,
  params: GlowFrameParams,
  cssW: number,
  cssH: number,
): void {
  const ctx = canvas.getContext("2d");
  if (!ctx || cssW < 2 || cssH < 2) return;

  // Keep CPU pixel buffer crisp while bounding pixel work on large panels.
  const dpr = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
  const maxScale = params.style === "blur" ? 1 : Math.min(dpr, 1.5);
  const pixelBudgetScale = Math.min(1, Math.sqrt(180_000 / Math.max(1, cssW * cssH)));
  const scale = Math.max(0.5, Math.min(maxScale, pixelBudgetScale));
  const w = Math.max(2, Math.round(cssW * scale));
  const h = Math.max(2, Math.round(cssH * scale));
  if (canvas.width !== w) canvas.width = w;
  if (canvas.height !== h) canvas.height = h;

  const image = ctx.createImageData(w, h);
  const data = image.data;

  const bleed = computeEdgeBleed(params.edge, params.padding);
  const sw = Math.max(4, cssW - bleed.bleedLeft - bleed.bleedRight);
  const sh = Math.max(4, cssH - bleed.bleedTop - bleed.bleedBottom);
  const pad = Math.max(4, params.padding);
  const pitch = Math.max(3, params.pitch);
  const styleIdx = STYLE_INDEX[params.style];
  const effectIdx = EFFECT_INDEX[params.effect];
  const stepPitch = styleIdx === 4 ? pitch * 0.5 : pitch;
  const coreRows = Math.max(0.25, (pad / pitch) * 0.16);
  const fadeRows = Math.max(1.2, (pad / pitch) * 0.78);
  const maxReach = Math.max(16, (coreRows + fadeRows) * pitch * 1.25);
  const reach = pad * 0.58;
  const feather = pad * 0.34;
  const tail = Math.max(1, reach + feather * 2.6);
  const power = Math.max(1, (5.5 * feather) / Math.max(1, reach));
  const shoulder = params.edge === "notch" ? Math.min(12, sh * 0.35) : 0;
  const density = 0.92;
  const verticalAxis = params.edge === "left" || params.edge === "right";
  const axisSpan = Math.max(1, verticalAxis ? cssH : cssW);
  const phase = params.clock / Math.max(0.25, params.periodSeconds);
  const stopCount = Math.max(1, Math.min(4, params.stopCount));
  const stops = params.colors.map((c) => parseCssColor(c));
  const pulseRgb = parseCssColor(params.pulseColor);
  const hasPulse = params.pulseProgress >= 0 && params.pulseProgress <= 1;
  const invW = 1 / w;
  const invH = 1 / h;
  const invScale = 1 / scale;

  for (let py = 0; py < h; py++) {
    const cssY = (py + 0.5) * invScale;
    const uvY = (py + 0.5) * invH;
    const localPy = cssY - bleed.bleedTop;
    const cellY = Math.floor(localPy / stepPitch);

    for (let px = 0; px < w; px++) {
      const cssX = (px + 0.5) * invScale;
      const localPx = cssX - bleed.bleedLeft;

      const pixelDist = contourDistance(localPx, localPy, sw, sh, params.radius, params.edge);
      if (pixelDist < 0) continue;
      if (shoulder > 0 && insideNotchShoulder(localPx, localPy, sw, sh, shoulder)) continue;

      const cellX = Math.floor(localPx / stepPitch);
      const sx = styleIdx === 0 ? cssX : (cellX + 0.5) * stepPitch + bleed.bleedLeft;
      const sy = styleIdx === 0 ? cssY : (cellY + 0.5) * stepPitch + bleed.bleedTop;
      const dist =
        styleIdx === 0
          ? pixelDist
          : contourDistance(sx - bleed.bleedLeft, sy - bleed.bleedTop, sw, sh, params.radius, params.edge);
      if (dist < 0) continue;

      let baseValue: number;
      if (styleIdx === 0) {
        baseValue = Math.pow(Math.max(0, 1 - dist / tail), power);
      } else {
        const fall = Math.max(0, dist / pitch - coreRows) / Math.max(0.01, fadeRows);
        if (fall > 1) continue;
        baseValue = Math.exp(-2.995732 * fall * fall);
      }

      const axisCoord = verticalAxis ? sy : sx;
      const fx = evaluateEffect(
        effectIdx,
        params.animating,
        phase,
        dist,
        pitch,
        axisCoord,
        axisSpan,
        cellX,
        cellY,
        maxReach,
        0.52,
      );

      let pulseBoost = 0;
      let pulseMix = 0;
      if (hasPulse) {
        const uvX = (px + 0.5) * invW;
        const pw = evaluatePulseWave(uvX, uvY, params.pulseProgress, params.pulseOrigin);
        pulseBoost = pw.boost;
        pulseMix = pw.mixAmount;
      }

      const value = clamp(baseValue * fx.gain + baseValue * pulseBoost * 1.1, 0, 1);
      if (value < 0.04) continue;

      let alpha = value;
      if (styleIdx > 0) {
        const lx = (cssX - sx) / stepPitch;
        const ly = (cssY - sy) / stepPitch;
        const threshold = (BAYER_4X4[(cellY & 3) * 4 + (cellX & 3)] + 0.5) / 16;
        const shiftNoise = hashCell(cellX, cellY, fx.noiseStep + 7);
        const shift =
          Math.min(fx.jitter * 2, Math.floor(shiftNoise * (fx.jitter * 2 + 1))) -
          fx.jitter;

        if (styleIdx === 1) {
          // dots
          const dotR = density * (0.07 + 0.45 * Math.sqrt(value));
          alpha = 1 - smoothstep(dotR - 0.05, dotR, Math.hypot(lx, ly));
        } else if (styleIdx === 4) {
          // braille
          const lit = 0.1 + 0.9 * value > threshold ? 0.45 + 0.55 * Math.sqrt(value) : 0;
          alpha = lit * (1 - smoothstep(density * 0.28, density * 0.35, Math.hypot(lx, ly)));
        } else if (styleIdx === 3) {
          // blocks
          if (Math.max(Math.abs(lx), Math.abs(ly)) > density * 0.5) {
            alpha = 0;
          } else {
            const level = clamp(clamp(Math.floor(value * 4 + threshold - 0.5), 0, 3) + shift, 0, 3);
            const mx = Math.floor((lx + 0.5) * 4);
            const my = Math.floor((ly + 0.5) * 4);
            const mark = (((mx + my * 3) % 4) + 4) % 4;
            alpha = mark < level + 1 ? 0.45 + 0.55 * Math.sqrt(value) : 0;
          }
        } else {
          // ascii (2) or binary (5)
          const letter =
            styleIdx === 5
              ? 0.1 + 0.9 * value > threshold
                ? 10
                : 9
              : clamp(clamp(Math.floor(value * 9 + threshold - 0.5), 0, 8) + shift, 0, 8);
          const gx = Math.floor((lx / density + 0.5) * 5);
          const gy = Math.floor((ly / density + 0.5) * 7);
          if (gx < 0 || gx >= 5 || gy < 0 || gy >= 7) {
            alpha = 0;
          } else {
            const bit = gy * 5 + gx;
            const word = bit < 32 ? GLYPH_LO[letter] : GLYPH_HI[letter];
            const ink = (word >>> (bit % 32)) & 1;
            alpha = ink ? (0.45 + 0.55 * Math.sqrt(value)) * (letter === 9 ? 0.35 : 1) : 0;
          }
        }
      }

      if (alpha <= 0.004) continue;

      const gradLoc = clamp(fx.location * stopCount - 0.5, 0, Math.max(0, stopCount - 1));
      const idx = Math.min(2, Math.floor(gradLoc));
      const frac = gradLoc - idx;
      let r = stops[idx][0] * (1 - frac) + stops[idx + 1][0] * frac;
      let g = stops[idx][1] * (1 - frac) + stops[idx + 1][1] * frac;
      let b = stops[idx][2] * (1 - frac) + stops[idx + 1][2] * frac;

      if (fx.sheen > 0) {
        r += (255 - r) * fx.sheen;
        g += (255 - g) * fx.sheen;
        b += (255 - b) * fx.sheen;
      }
      if (pulseMix > 0) {
        const hotBoost = 0.35 * pulseBoost;
        const pr = pulseRgb[0] + (255 - pulseRgb[0]) * hotBoost;
        const pg = pulseRgb[1] + (255 - pulseRgb[1]) * hotBoost;
        const pb = pulseRgb[2] + (255 - pulseRgb[2]) * hotBoost;
        r += (pr - r) * pulseMix;
        g += (pg - g) * pulseMix;
        b += (pb - b) * pulseMix;
      }

      const effStrength = Math.min(1, params.intensity + pulseBoost * 0.35);
      const outA = Math.round(clamp(alpha * effStrength, 0, 1) * 255);
      const offset = (py * w + px) * 4;
      data[offset] = Math.round(r);
      data[offset + 1] = Math.round(g);
      data[offset + 2] = Math.round(b);
      data[offset + 3] = outA;
    }
  }

  ctx.putImageData(image, 0, 0);
}

/**
 * Canvas 2D rim renderer supporting all 6 styles, all 6 effects, and directional pulse.
 * Serves both as the full fallback when WebGPU is unavailable and as the zero-loop
 * resting renderer for `reducedMotion` or first-paint before WebGPU compiles.
 */
export const StaticRim = forwardRef<RimRendererHandle, StaticRimProps>(
  function StaticRim({ params, boxWidth, boxHeight, hidden = false }, ref) {
    const canvasRef = useRef<HTMLCanvasElement>(null);
    const sizeRef = useRef({ boxWidth, boxHeight });
    sizeRef.current = { boxWidth, boxHeight };

    useImperativeHandle(
      ref,
      () => ({
        draw(nextParams: GlowFrameParams) {
          const canvas = canvasRef.current;
          if (!canvas) return;
          renderCanvas2DFrame(
            canvas,
            nextParams,
            sizeRef.current.boxWidth,
            sizeRef.current.boxHeight,
          );
        },
      }),
      [],
    );

    useEffect(() => {
      const canvas = canvasRef.current;
      if (!canvas || boxWidth < 2 || boxHeight < 2) return;
      renderCanvas2DFrame(canvas, params, boxWidth, boxHeight);
    }, [params, boxWidth, boxHeight]);

    useEffect(() => {
      const canvas = canvasRef.current;
      return () => {
        if (canvas) {
          canvas.width = 0;
          canvas.height = 0;
        }
      };
    }, []);

    return (
      <canvas
        ref={canvasRef}
        data-renderer="canvas2d"
        style={{
          position: "absolute",
          inset: 0,
          width: "100%",
          height: "100%",
          display: "block",
          pointerEvents: "none",
          opacity: hidden ? 0 : 1,
        }}
      />
    );
  },
);
