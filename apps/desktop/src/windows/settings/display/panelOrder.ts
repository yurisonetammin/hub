import type { PanelSectionId } from "../../../types";

export const ALL_PANEL_SECTIONS: readonly PanelSectionId[] = [
  "blocks",
  "tokens",
  "sessions",
  "quotaHistory",
  "planValue",
];

export const DEFAULT_PANEL_SECTIONS: readonly PanelSectionId[] = [
  "blocks",
  "tokens",
  "sessions",
];

/**
 * The backend only stores the *enabled* sections in their display order, so a
 * disabled section would fall back to the built-in order after a restart. The
 * full display order therefore lives locally as well; an absent or stale entry
 * degrades to the existing merge, so an upgrade never reorders anything.
 */
const ORDER_KEY = "hud.panel_order";

export function isPanelSectionId(value: unknown): value is PanelSectionId {
  return typeof value === "string"
    && (ALL_PANEL_SECTIONS as readonly string[]).includes(value);
}

/** Keeps known ids once, in `current` then `enabled` then built-in order. */
export function mergeSectionOrder(
  current: readonly PanelSectionId[],
  enabled: readonly PanelSectionId[],
): PanelSectionId[] {
  const next: PanelSectionId[] = [];
  for (const id of current) if (isPanelSectionId(id) && !next.includes(id)) next.push(id);
  for (const id of enabled) if (isPanelSectionId(id) && !next.includes(id)) next.push(id);
  for (const id of ALL_PANEL_SECTIONS) if (!next.includes(id)) next.push(id);
  return next;
}

/**
 * Moves one entry. Returns the original array (same reference) when the move
 * is a no-op, so callers can skip persistence with an identity check.
 */
export function moveItem<T>(list: readonly T[], from: number, to: number): readonly T[] {
  if (from < 0 || from >= list.length) return list;
  if (to < 0 || to >= list.length || from === to) return list;
  const next = [...list];
  const [moved] = next.splice(from, 1);
  next.splice(to, 0, moved);
  return next;
}

export function loadPanelOrder(): PanelSectionId[] {
  if (typeof localStorage === "undefined") return [];
  try {
    const raw = localStorage.getItem(ORDER_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(isPanelSectionId);
  } catch {
    return [];
  }
}

export function savePanelOrder(order: readonly PanelSectionId[]): void {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(ORDER_KEY, JSON.stringify(order));
  } catch {
    // Storage unavailable: the backend still keeps the enabled order.
  }
}
