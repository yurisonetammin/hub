// Tiered 24 / 12 / 6 fps frame scheduling for BotMotion.
import type { BotMotion } from "./bot-motion";
import { BotMoves } from "./bot-moves";
import { BotPace } from "./bot-pace";
import { isAttention, isWorking } from "./bot-state";
import type { BotPaceTier } from "./types";

export function computeNextFrame(
  motion: BotMotion,
  now: number,
  age: number,
  wanted: number,
  dozing: boolean,
): { wait: number | null; tier: BotPaceTier } {
  if (motion.isAtRest) {
    return { wait: null, tier: "still" };
  }
  const at = (t: number) => BotPace.frame(t, now) - now;
  const every = (p: number) => BotPace.next(now, p) - now;

  if (age < 0) {
    return { wait: at(motion.since), tier: "calm" };
  }
  if (
    motion.morph !== wanted ||
    motion.act ||
    motion.blinking ||
    age < 0.3 ||
    motion.event ||
    motion.pending ||
    motion.greeting !== null
  ) {
    return { wait: every(BotPace.lively), tier: "lively" };
  }
  // 24 fps during waiting bounce/active transitions and celebration pop.
  if (motion.turnsToCard) {
    if (age < 0.45) return { wait: every(BotPace.lively), tier: "lively" };
  } else if (isAttention(motion.look)) {
    if (age < BotMoves.firstMove || motion.moving(age)) {
      return { wait: every(BotPace.lively), tier: "lively" };
    }
  } else if (motion.look === "done" && age < 1.6) {
    return { wait: every(BotPace.lively), tier: "lively" };
  }

  // 12 fps during steady working/thinking or live pointer eye tracking; 6 fps during calm idle.
  const workingPace = isWorking(motion.look) && !motion.state.holds;
  let pace: number | null =
    motion.following || workingPace
      ? BotPace.following
      : motion.breathes(dozing) || motion.currentSpinRate(now, dozing) !== 0
        ? BotPace.calm
        : null;

  let next = Infinity;
  if (motion.blinksOn) next = Math.min(next, motion.nextBlink);
  if (motion.hasActs) next = Math.min(next, motion.nextActAt);
  if (motion.greetAfterAt !== null) next = Math.min(next, motion.greetAfterAt);
  if (motion.visitEndAt !== null) next = Math.min(next, motion.visitEndAt);

  if (isAttention(motion.look) && !motion.turnsToCard) {
    if (motion.pulses && age < BotMoves.fullWait) pace = BotPace.following;
    next = Math.min(next, motion.since + BotMoves.move(age).next);
  } else if (
    motion.look.startsWith("tool-") &&
    !motion.limbed &&
    !motion.state.holds
  ) {
    next = Math.min(
      next,
      motion.beatsFrom + BotMoves.nextBob(now - motion.beatsFrom),
    );
  } else if (
    motion.look === "thinking" &&
    !motion.state.holds &&
    !motion.state.hovered
  ) {
    next = Math.min(next, BotMoves.nextPonder(now));
    if (motion.sign === "ellipsis") {
      next = Math.min(next, (Math.floor(now * 3 + 1e-6) + 1) / 3);
    }
  }
  if (motion.limbed && motion.hasStanceBeats) {
    next = Math.min(next, BotPace.next(now, BotMoves.beat));
  }

  const tier: BotPaceTier =
    pace === BotPace.lively
      ? "lively"
      : pace === BotPace.following
        ? "following"
        : pace === BotPace.calm
          ? "calm"
          : "still";
  const byPace = pace === null ? null : every(pace);
  const byTime = Number.isFinite(next) ? at(next) : null;
  const wait =
    byPace === null ? byTime : Math.min(byPace, byTime ?? byPace);
  return { wait, tier };
}
