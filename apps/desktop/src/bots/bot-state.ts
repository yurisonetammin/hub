import type { SessionStatus } from "../types";
import type {
  BotBadge,
  BotCard,
  BotCue,
  BotEvent,
  BotFacing,
  BotLook,
  BotPhase,
  BotSign,
  BotState,
  BotStatusInput,
} from "./types";

export type {
  BotBadge,
  BotCard,
  BotCue,
  BotEvent,
  BotFacing,
  BotLook,
  BotPhase,
  BotSign,
  BotState,
  BotStatusInput,
};

export const BOT_EVENT_FRESHNESS = 3;
export const BOT_CARD_LONG_TURN = 600;

export const BOT_SIGNS: readonly BotSign[] = [
  "exclamation",
  "question",
  "lines",
  "cross",
  "hourglass",
  "ellipsis",
  "z",
];

export function botState(value: Partial<BotState> = {}): BotState {
  return {
    look: "idle",
    subagents: false,
    badge: null,
    hovered: false,
    holds: false,
    card: "done",
    facing: null,
    ...value,
  };
}

export const isAttention = (look: BotLook): boolean =>
  look === "permission" || look === "question" || look === "plan";

export const isWorking = (look: BotLook): boolean =>
  look === "compacting" ||
  look === "thinking" ||
  look.startsWith("tool-") ||
  look === "plain";

export const isCalm = (look: BotLook): boolean =>
  look === "no-news" || look === "idle" || look === "asleep";

export const staysInPlace = (look: BotLook): boolean =>
  isWorking(look) || isCalm(look);

export const eventRank = (event: BotEvent): number =>
  ({ start: 0, "limit-hit": 1, failed: 2 })[event];

export const badgeSign = (badge: BotBadge): BotSign =>
  badge === "failed" ? "cross" : "hourglass";

export function shownSign(
  one: BotSign | null,
  other: BotSign | null,
): BotSign | null {
  if (!one || !other) return one ?? other;
  return BOT_SIGNS.indexOf(one) <= BOT_SIGNS.indexOf(other) ? one : other;
}

export function stillSign(state: BotState): BotSign | null {
  const sign: BotSign | null =
    state.look === "permission"
      ? "exclamation"
      : state.look === "question"
        ? "question"
        : state.look === "plan"
          ? "lines"
          : null;
  return shownSign(sign, state.badge ? badgeSign(state.badge) : null);
}

export function botPhaseState(phase: BotPhase): BotState {
  return botState(
    phase === "working"
      ? { look: "plain" }
      : phase === "asking"
        ? { look: "permission" }
        : phase === "done"
          ? { look: "done" }
          : phase === "opened"
            ? { hovered: true }
            : {},
  );
}

export function facingAim(facing: BotFacing): readonly [number, number] {
  return (
    { left: [-0.6, 0], right: [0.6, 0], up: [0, -0.6], down: [0, 0.6] } as const
  )[facing];
}

export function sameBotState(one: BotState, other: BotState): boolean {
  return (
    one.look === other.look &&
    one.subagents === other.subagents &&
    one.badge === other.badge &&
    one.hovered === other.hovered &&
    one.holds === other.holds &&
    one.card === other.card &&
    one.facing === other.facing
  );
}

const COMPACT_RE = /\b(compact|compress|summariz)/i;
const PLAN_RE = /\b(plan|planning|architect)/i;
const EDIT_RE = /\b(edit|write|patch|create|modify|save|format|apply|refactor)/i;
const READ_RE = /\b(read|search|grep|glob|find|inspect|list|fetch|web|browse|look)/i;
const LONG_CMD_RE = /\b(test|build|compile|cargo|npm|pnpm|yarn|pytest|webpack|vite|docker|deploy|install)/i;
const CMD_RE = /\b(bash|shell|exec|run|cmd|command|terminal|tool|mcp|call)/i;

export function classifyRunningActivity(
  activity?: string,
  hasActiveTools?: boolean,
): BotLook {
  const text = (activity ?? "").trim();
  if (text && COMPACT_RE.test(text)) return "compacting";
  if (text && PLAN_RE.test(text)) return "plan";
  if (text && EDIT_RE.test(text)) return "tool-edit";
  if (text && LONG_CMD_RE.test(text)) return "tool-long-command";
  if (text && READ_RE.test(text)) return "tool-read";
  if (hasActiveTools || (text && CMD_RE.test(text))) return "tool-command";
  return "thinking";
}

/** Maps Agent HUD's SessionStatus + activity metadata into Living Bot state. */
export function mapSessionToBotState(input: BotStatusInput): BotState {
  const base = {
    subagents: Boolean(input.subagents),
    hovered: Boolean(input.hovered),
    facing: input.facing ?? null,
  };
  switch (input.status) {
    case "waiting_approval":
      return botState({ ...base, look: "permission" });
    case "waiting_input":
      return botState({ ...base, look: "question" });
    case "running":
      return botState({
        ...base,
        look: classifyRunningActivity(input.activity, input.hasActiveTools),
      });
    case "done":
      return botState({ ...base, look: "done", card: "done" });
    case "error":
      return botState({ ...base, look: "idle", badge: "failed" });
    case "idle":
    default:
      return botState({ ...base, look: "idle" });
  }
}

/** Produces a one-shot animation cue when session status transitions cleanly. */
export function cueForStatusTransition(
  prev: SessionStatus | null,
  next: SessionStatus,
  now: number,
): BotCue | null {
  if (prev === next) return null;
  if (next === "error") return { event: "failed", at: now };
  if (prev === "idle" && next === "running") return { event: "start", at: now };
  return null;
}
