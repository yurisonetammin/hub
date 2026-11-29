import type { DockSide } from "./types";

/**
 * The fixed per-screen canvas, in CSS pixels — the mirror of the backend's
 * `compute_canvas`. The rail hugs the screen edge; the drawer grows inward
 * from it with zero gap, so the two read as one island.
 */
export const RAIL_W = 56;
export const RAIL_H = 340;
export const DRAWER_W = 416;
export const DRAWER_H = 580;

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
  const canvasH = RAIL_H + DRAWER_H;
  const canvasW = Math.max(DRAWER_W, RAIL_H);
  const railY = side === "top" ? 0 : DRAWER_H;
  const drawerY = side === "top" ? RAIL_H : 0;
  return {
    canvasW,
    canvasH,
    railX: Math.floor((canvasW - RAIL_H) / 2),
    railY,
    railW: RAIL_H,
    railH: RAIL_W,
    drawerX: 0,
    drawerY,
    drawerW: canvasW,
    drawerH: DRAWER_H,
  };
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
