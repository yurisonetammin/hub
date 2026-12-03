import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";
import { createGpuRimPainter, type GpuRimPainter } from "./gpuContext";
import type { RimRendererHandle } from "./StaticRim";
import type { GlowFrameParams } from "./types";

interface GpuRimProps {
  params: GlowFrameParams;
  shown: boolean;
  onReady: () => void;
  onUnavailable: () => void;
}

/**
 * WebGPU-accelerated rim renderer.
 * Draws only when props change, when the host resizes, or when driven by
 * HUDGlow's power-saving frame pacer via `RimRendererHandle.draw()`.
 */
export const GpuRim = forwardRef<RimRendererHandle, GpuRimProps>(
  function GpuRim({ params, shown, onReady, onUnavailable }, ref) {
    const hostRef = useRef<HTMLDivElement>(null);
    const painterRef = useRef<GpuRimPainter | null>(null);
    const latestParamsRef = useRef(params);
    latestParamsRef.current = params;
    const callbacksRef = useRef({ onReady, onUnavailable });
    callbacksRef.current = { onReady, onUnavailable };

    useImperativeHandle(
      ref,
      () => ({
        draw(nextParams: GlowFrameParams) {
          latestParamsRef.current = nextParams;
          painterRef.current?.render(nextParams);
        },
      }),
      [],
    );

    useEffect(() => {
      const host = hostRef.current;
      if (!host) return;

      const painter = createGpuRimPainter({
        host,
        initialParams: latestParamsRef.current,
        onReady: () => callbacksRef.current.onReady(),
        onUnavailable: () => callbacksRef.current.onUnavailable(),
      });
      painterRef.current = painter;

      const syncSize = (entry?: ResizeObserverEntry) => {
        const dpr = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
        const cssW = entry ? entry.contentRect.width : host.clientWidth;
        const cssH = entry ? entry.contentRect.height : host.clientHeight;
        const dpb = entry?.devicePixelContentBoxSize?.[0];
        const pixW = dpb ? dpb.inlineSize : Math.round(cssW * dpr);
        const pixH = dpb ? dpb.blockSize : Math.round(cssH * dpr);
        if (cssW > 0 && cssH > 0) {
          painter.resize(cssW, cssH, Math.max(1, pixW), Math.max(1, pixH));
        }
      };

      syncSize();

      const observer = new ResizeObserver((entries) => {
        const first = entries[0];
        if (first) syncSize(first);
      });
      try {
        observer.observe(host, { box: "device-pixel-content-box" });
      } catch {
        observer.observe(host);
      }

      return () => {
        observer.disconnect();
        painterRef.current = null;
        painter.dispose();
      };
    }, []);

    useEffect(() => {
      painterRef.current?.render(params);
    }, [params]);

    return (
      <div
        ref={hostRef}
        style={{
          position: "absolute",
          inset: 0,
          width: "100%",
          height: "100%",
          pointerEvents: "none",
          opacity: shown ? 1 : 0,
          transition: "opacity 160ms ease-out",
        }}
      />
    );
  },
);
