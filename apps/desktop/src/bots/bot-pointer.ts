// Lightweight shared mouse pointer tracker for real-time bot eye tracking.
// Uses a single passive window listener ref-counted across all mounted bots.
import type { PointerPosition } from "./types";

export interface PointerSnapshot {
  x: number;
  y: number;
  active: boolean;
  updatedAt: number;
}

type Listener = (snapshot: PointerSnapshot) => void;

const listeners = new Set<Listener>();
const state: PointerSnapshot = {
  x: 0,
  y: 0,
  active: false,
  updatedAt: -Infinity,
};

let attached = false;
let rafId: number | null = null;

function flushNotify() {
  rafId = null;
  for (const listener of listeners) {
    listener(state);
  }
}

function scheduleNotify() {
  if (rafId !== null) return;
  if (typeof requestAnimationFrame === "function") {
    rafId = requestAnimationFrame(flushNotify);
  } else {
    flushNotify();
  }
}

function handlePointerMove(event: PointerEvent) {
  state.x = event.clientX;
  state.y = event.clientY;
  state.active = true;
  state.updatedAt = performance.now() / 1000;
  scheduleNotify();
}

function handlePointerLeave() {
  if (!state.active) return;
  state.active = false;
  state.updatedAt = performance.now() / 1000;
  scheduleNotify();
}

function attach() {
  if (attached || typeof window === "undefined") return;
  attached = true;
  window.addEventListener("pointermove", handlePointerMove, { passive: true });
  window.addEventListener("blur", handlePointerLeave, { passive: true });
  document.documentElement?.addEventListener("pointerleave", handlePointerLeave, {
    passive: true,
  });
}

function detach() {
  if (!attached || typeof window === "undefined") return;
  attached = false;
  window.removeEventListener("pointermove", handlePointerMove);
  window.removeEventListener("blur", handlePointerLeave);
  document.documentElement?.removeEventListener(
    "pointerleave",
    handlePointerLeave,
  );
  if (rafId !== null && typeof cancelAnimationFrame === "function") {
    cancelAnimationFrame(rafId);
    rafId = null;
  }
}

export function getPointerSnapshot(): Readonly<PointerSnapshot> {
  return state;
}

export function subscribePointer(listener: Listener): () => void {
  listeners.add(listener);
  if (listeners.size === 1) attach();
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) detach();
  };
}

/**
 * Computes normalized eye gaze vector [aimX, aimY] in [-1, 1] from a bot's
 * bounding rect toward either an explicit external pointer or the shared window
 * cursor. Applies smooth radial saturation so nearby cursors track crisply and
 * distant cursors still draw natural glancing attention.
 */
export function aimFromRect(
  rect: DOMRect | null,
  external?: PointerPosition | null,
  maxRadius = 180,
): readonly [number, number] {
  if (!rect || rect.width <= 0 || rect.height <= 0) return [0, 0];
  let px: number;
  let py: number;
  if (external) {
    px = external.x;
    py = external.y;
  } else {
    if (!state.active) return [0, 0];
    px = state.x;
    py = state.y;
  }
  const cx = rect.left + rect.width * 0.5;
  const cy = rect.top + rect.height * 0.5;
  const dx = px - cx;
  const dy = py - cy;
  const dist = Math.hypot(dx, dy);
  if (dist < 1) return [0, 0];
  const scale = Math.max(rect.width * 1.4, Math.min(maxRadius, 140));
  const mag = Math.tanh(dist / scale);
  return [
    Math.max(-1, Math.min(1, (dx / dist) * mag)),
    Math.max(-1, Math.min(1, (dy / dist) * mag)),
  ];
}
