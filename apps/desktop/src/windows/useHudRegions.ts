import { useEffect, useRef } from "react";
import { api } from "../api";
import type { HudPointerEvent, InteractiveRegion } from "../screenTypes";

/**
 * Reports the viewport rectangles marked `data-hud-region` to the native
 * click-through poller, so the transparent window passes the cursor through
 * everywhere else. Re-reports on DOM growth/shrink and window resize; a
 * window that reported nothing is treated as fully pass-through, so a hidden
 * surface never blocks the user's apps.
 */
export function useHudRegions(screenId: string | null, active: boolean) {
  useEffect(() => {
    if (!active) return;
    let frame = 0;
    let last = "";
    const report = () => {
      const regions: InteractiveRegion[] = [];
      document.querySelectorAll("[data-hud-region]").forEach((el) => {
        const rect = el.getBoundingClientRect();
        if (rect.width > 0 && rect.height > 0) {
          regions.push({
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
          });
        }
      });
      const signature = JSON.stringify(regions);
      if (signature === last) return;
      last = signature;
      void api.reportRegions(regions, screenId).catch(() => {});
    };
    const schedule = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(report);
    };
    schedule();
    const observer = new MutationObserver(schedule);
    observer.observe(document.body, { subtree: true, childList: true, attributes: true });
    window.addEventListener("resize", schedule);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", schedule);
      cancelAnimationFrame(frame);
      // Leave pass-through behind: a torn-down page owns no rects.
      void api.reportRegions([], screenId).catch(() => {});
    };
  }, [screenId, active]);
}

/**
 * Native pointer samples for this window: hover transitions that must work
 * even when the DOM enter/leave delivery missed the input flip (the poller
 * toggles cursor acceptance without synthesizing a DOM event).
 */
export function useHudPointer(handler: (pointer: HudPointerEvent) => void) {
  const handlerRef = useRef(handler);
  handlerRef.current = handler;
  useEffect(() => {
    let active = true;
    const off = api.subscribePointer((pointer) => {
      if (active) handlerRef.current(pointer);
    });
    return () => {
      active = false;
      void off.then((unlisten) => unlisten()).catch(() => {});
    };
  }, []);
}
