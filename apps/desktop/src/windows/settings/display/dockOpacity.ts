import { useSyncExternalStore } from "react";

/** An unset override inherits the established surface transparency. */
export const DOCK_OPACITY_KEY = "hud.dock_opacity";
export const DOCK_OPACITY_MIN = 0.4;
export const DOCK_OPACITY_MAX = 1;

/** `null` means "follow the shared surface transparency". */
export type DockOpacity = number | null;

function clamp(value: number): number {
  return Math.min(DOCK_OPACITY_MAX, Math.max(DOCK_OPACITY_MIN, value));
}

function readStored(): DockOpacity {
  if (typeof localStorage === "undefined") return null;
  try {
    const raw = localStorage.getItem(DOCK_OPACITY_KEY);
    if (raw === null) return null;
    const parsed = Number.parseFloat(raw);
    return Number.isFinite(parsed) ? clamp(parsed) : null;
  } catch {
    return null;
  }
}

let current: DockOpacity = readStored();
const listeners = new Set<() => void>();

export function getDockOpacity(): DockOpacity {
  return current;
}

export function setDockOpacity(next: DockOpacity): void {
  const value = next === null ? null : clamp(next);
  if (value === current) return;
  current = value;
  try {
    if (value === null) localStorage.removeItem(DOCK_OPACITY_KEY);
    else localStorage.setItem(DOCK_OPACITY_KEY, String(value));
  } catch {
    // Storage unavailable: the in-memory value still drives this session.
  }
  notify();
}

function notify(): void {
  for (const listener of [...listeners]) listener();
}

if (typeof window !== "undefined") {
  window.addEventListener("storage", (event) => {
    if (event.key !== DOCK_OPACITY_KEY && event.key !== null) return;
    const next = readStored();
    if (next === current) return;
    current = next;
    notify();
  });
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useDockOpacity(): [DockOpacity, (next: DockOpacity) => void] {
  const value = useSyncExternalStore(subscribe, getDockOpacity, getDockOpacity);
  return [value, setDockOpacity];
}

/** Effective Dock opacity: the independent value, or the shared one when unset. */
export function resolveDockOpacity(
  override: DockOpacity,
  surfaceOpacity: number,
): number {
  return override === null ? surfaceOpacity : override;
}
