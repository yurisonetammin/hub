import type { DockSide, HudMode } from "./types";

/**
 * The fixed per-screen canvas, in CSS pixels — the mirror of the backend's
 * `compute_canvas`. The rail hugs the screen edge; the drawer grows inward
 * from it with zero gap, so the two read as one island.
 */
export const RAIL_W = 46;
export const RAIL_H = 440;
export const RAIL_HORIZONTAL_W = 900;
export const DRAWER_W = 480;
export const DRAWER_H = 740;

/**
 * Top-center Notch ("Dynamic Island") canvas dimensions in CSS pixels.
 * Must mirror `NOTCH_*` constants in `apps/desktop/src-tauri/src/hud_screens.rs`.
 */
export const NOTCH_CANVAS_W = 920;
export const NOTCH_BAR_W = 860;
export const NOTCH_BAR_H = 38;
export const NOTCH_PANEL_W = 480;
export const NOTCH_PANEL_H = 740;
export const NOTCH_PAD = 10;
export const NOTCH_CANVAS_H = NOTCH_BAR_H + NOTCH_PANEL_H + NOTCH_PAD;

export function railIsVertical(side: DockSide): boolean {
  return side === "left" || side === "right";
}

export interface CanvasLayout {
  canvasW: number;
  canvasH: number;
  railX: number;
  railY: number;
  railW: number;
  railH: number;
  drawerX: number;
  drawerY: number;
  drawerW: number;
  drawerH: number;
}

export function canvasLayout(side: DockSide): CanvasLayout {
  if (railIsVertical(side)) {
    const canvasW = RAIL_W + DRAWER_W;
    const canvasH = Math.max(DRAWER_H, RAIL_H);
    const railX = side === "left" ? 0 : DRAWER_W;
    const drawerX = side === "left" ? RAIL_W : 0;
    return {
      canvasW,
      canvasH,
      railX,
      railY: Math.floor((canvasH - RAIL_H) / 2),
      railW: RAIL_W,
      railH: RAIL_H,
      drawerX,
      drawerY: 0,
      drawerW: DRAWER_W,
      drawerH: canvasH,
    };
  }
  const canvasH = RAIL_W + DRAWER_H;
  const canvasW = Math.max(DRAWER_W, RAIL_HORIZONTAL_W);
  const railY = side === "top" ? 0 : DRAWER_H;
  const drawerY = side === "top" ? RAIL_W : 0;
  return {
    canvasW,
    canvasH,
    railX: Math.floor((canvasW - RAIL_HORIZONTAL_W) / 2),
    railY,
    railW: RAIL_HORIZONTAL_W,
    railH: RAIL_W,
    drawerX: Math.floor((canvasW - DRAWER_W) / 2),
    drawerY,
    drawerW: DRAWER_W,
    drawerH: DRAWER_H,
  };
}

/**
 * Top-center Notch canvas layout matching Rust `hud_screens::canvas_for` when
 * `hud_mode === "notch"`. The compact island bar (`rail*`) sits centered at
 * y=0 and the expandable panel (`drawer*`) drops directly below it.
 */
export function notchCanvasLayout(): CanvasLayout {
  return {
    canvasW: NOTCH_CANVAS_W,
    canvasH: NOTCH_CANVAS_H,
    railX: Math.floor((NOTCH_CANVAS_W - NOTCH_BAR_W) / 2),
    railY: 0,
    railW: NOTCH_BAR_W,
    railH: NOTCH_BAR_H,
    drawerX: Math.floor((NOTCH_CANVAS_W - NOTCH_PANEL_W) / 2),
    drawerY: NOTCH_BAR_H,
    drawerW: NOTCH_PANEL_W,
    drawerH: NOTCH_PANEL_H,
  };
}

export function clampedNotchGeometry(viewW: number, viewH: number) {
  const n = notchCanvasLayout();
  const canvasW = Math.min(n.canvasW, viewW);
  const canvasH = Math.min(n.canvasH, viewH);
  const barW = Math.min(n.railW, Math.max(280, canvasW - 32));
  const panelW = Math.min(n.drawerW, Math.max(320, canvasW - 16));
  const panelH = Math.min(n.drawerH, Math.max(340, canvasH - n.railH - 8));
  return {
    canvasW,
    canvasH,
    barX: Math.floor((canvasW - barW) / 2),
    barY: 0,
    barW,
    barH: n.railH,
    panelX: Math.floor((canvasW - panelW) / 2),
    panelY: n.railH,
    panelW,
    panelH,
  };
}

export function clampedSimpleLayout(side: DockSide, viewW: number, viewH: number): CanvasLayout {
  const raw = canvasLayout(side);
  const vertical = railIsVertical(side);
  const canvasW = Math.min(raw.canvasW, viewW);
  const canvasH = Math.min(raw.canvasH, viewH);
  const railW = vertical ? raw.railW : Math.min(raw.railW, Math.max(280, canvasW - 16));
  const railH = vertical ? Math.min(raw.railH, Math.max(220, canvasH - 16)) : raw.railH;
  const drawerW = vertical
    ? Math.min(raw.drawerW, Math.max(300, canvasW - railW))
    : Math.min(raw.drawerW, Math.max(320, canvasW - 16));
  const drawerH = vertical
    ? Math.min(raw.drawerH, canvasH)
    : Math.min(raw.drawerH, Math.max(340, canvasH - railH));
  return {
    canvasW,
    canvasH,
    railX: vertical ? (side === "left" ? 0 : drawerW) : Math.floor((canvasW - railW) / 2),
    railY: vertical ? Math.floor((canvasH - railH) / 2) : (side === "top" ? 0 : drawerH),
    railW,
    railH,
    drawerX: vertical ? (side === "left" ? railW : 0) : Math.floor((canvasW - drawerW) / 2),
    drawerY: vertical ? 0 : (side === "top" ? railH : 0),
    drawerW,
    drawerH,
  };
}

/** Resolves the active canvas layout for the current HUD form factor and edge. */
export function canvasLayoutForMode(mode: HudMode, side: DockSide): CanvasLayout {
  return mode === "notch" ? notchCanvasLayout() : canvasLayout(side);
}

/** The edge of the canvas the rail hugs, for the collapsed peek strip. */
export type ScreenEdge = "left" | "right" | "top" | "bottom";

export function screenEdge(side: DockSide): ScreenEdge {
  return side;
}

export function nextDockSide(side: DockSide): DockSide {
  switch (side) {
    case "right":
      return "left";
    case "left":
      return "bottom";
    case "bottom":
      return "top";
    default:
      return "right";
  }
}
