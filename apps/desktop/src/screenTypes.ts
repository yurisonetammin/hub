import type { AgentKind, DockSide, HudConfig, HudSnapshot, MonitorInfoView } from "./types";

/** MonitorInfoView plus the persistent display identity the backend now sends. */
export interface MonitorInfoViewEx extends MonitorInfoView {
  runtime_id: string;
  persistent_id: string | null;
  screen_id: string;
}

/** One display's HUD view: identity, layout override, and rail runtime state. */
export interface ScreenHudView {
  screen_id: string;
  /** Rail window label on this screen; the target screen keeps `hud-rail`. */
  window_label: string;
  index: number;
  name: string;
  is_primary: boolean;
  enabled: boolean;
  /** The screen the configured HUD (and drawer) is pinned to. */
  is_target: boolean;
  dock_side: DockSide;
  rail_y_ratio: number;
  drawer_pinned: boolean;
  rail_collapsed: boolean;
  /** Whether this screen's in-canvas drawer is currently expanded. */
  drawer_open: boolean;
  /** Agent kinds this screen's rail shows; empty means every session. */
  agent_filter: AgentKind[];
  merge_notch_bubbles?: boolean;
}

/** Native pointer sample for this window, from the click-through poller. */
export interface HudPointerEvent {
  label: string;
  screen_id: string | null;
  inside: boolean;
  x: number | null;
  y: number | null;
  buttons: number | null;
  alt_key: boolean | null;
  ctrl_key: boolean | null;
  meta_key: boolean | null;
  shift_key: boolean | null;
}

/** A rectangle the page accepts clicks in, in CSS pixels relative to the viewport. */
export interface InteractiveRegion {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** HudSnapshot plus the per-screen HUD state and the extended config. */
export interface HudSnapshotEx extends HudSnapshot {
  config: HudConfigEx;
  screens: ScreenHudView[];
}

/** HudConfig plus the persistent target screen and multi-screen switches. */
export interface HudConfigEx extends HudConfig {
  screen_id: string | null;
  hud_on_all_screens: boolean;
}
