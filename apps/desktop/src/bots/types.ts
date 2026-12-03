import type { AgentKind, SessionStatus } from "../types";

export type BotLook =
  | "permission"
  | "question"
  | "plan"
  | "compacting"
  | "thinking"
  | "tool-edit"
  | "tool-command"
  | "tool-read"
  | "tool-long-command"
  | "plain"
  | "no-news"
  | "idle"
  | "asleep"
  | "done";

export type BotTool = "edit" | "command" | "read" | "long-command";
export type BotEvent = "start" | "failed" | "limit-hit";
export type BotBadge = "failed" | "limited";
export type BotCard = "done" | "long-done" | "reset";
export type BotFacing = "left" | "right" | "up" | "down";
export type BotPhase = "idle" | "working" | "asking" | "done" | "opened";
export type BotSign =
  | "exclamation"
  | "question"
  | "lines"
  | "cross"
  | "hourglass"
  | "ellipsis"
  | "z";

export type BotPaceTier = "lively" | "following" | "calm" | "still";

export interface BotState {
  look: BotLook;
  subagents: boolean;
  badge: BotBadge | null;
  hovered: boolean;
  holds: boolean;
  card: BotCard;
  facing: BotFacing | null;
}

/** `at` uses performance.now() / 1000, the shared monotonic animation clock. */
export interface BotCue {
  event: BotEvent;
  at: number;
}

export interface BotStatusInput {
  status: SessionStatus;
  activity?: string;
  hasActiveTools?: boolean;
  subagents?: boolean;
  hovered?: boolean;
  facing?: BotFacing | null;
}

export interface PointerPosition {
  x: number;
  y: number;
}

export type BotAgent = AgentKind;
