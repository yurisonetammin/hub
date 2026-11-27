import type { AgentKind } from "./types";

export type HudPanelName = "live" | "ledger";
export type HudPanelSlot = "filters" | "sessions" | "summary" | "accounts" | "relays" | "budget" | "trend" | "breakdown";

export type HudPanelMeasure =
  | "sessions" | "running" | "today_tokens" | "today_cost" | "total_tokens" | "total_cost"
  | "daily_tokens" | "daily_cost";

export interface HudNodeStyle {
  color?: string | null;
  background?: string | null;
  borderColor?: string | null;
  radius?: number | null;
  padding?: number | null;
  gap?: number | null;
  width?: number | null;
  fontSize?: number | null;
  bold?: boolean;
  align?: "start" | "center" | "end" | "stretch" | null;
  colSpan?: number | null;
  rowSpan?: number | null;
}

export interface HudPanelNode {
  id: string;
  type: "row" | "column" | "grid" | "slot" | "text" | "divider" | "clock" | "metric" | "quota" | "balance" | "chart" | "repeat" | "field";
  children?: HudPanelNode[];
  style?: HudNodeStyle;
  columns?: number;
  slot?: HudPanelSlot;
  text?: string;
  label?: string;
  measure?: HudPanelMeasure;
  variant?: "bar" | "ring" | "number";
  agent?: AgentKind;
  window?: string;
  remaining?: boolean;
  collection?: "sessions" | "windows" | "balances";
  limit?: number;
  field?: "agent" | "title" | "status" | "model" | "provider" | "window" | "used" | "remaining" | "balance" | "currency";
}
