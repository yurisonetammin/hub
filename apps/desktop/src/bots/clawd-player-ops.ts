// Helper transitions, gaze sector math, and picture projection for ClawdPlayer.
import type { SpritePicture } from "./clawd";
import { shownSign, type BotSign } from "./bot-state";
import {
  clawdClips,
  sameFrame,
  standing,
  type ClawdClip,
  type ClawdFrame,
} from "./clawd-clips";
import { exitLead, outroSteps, type Step } from "./clawd-script";

export function buildLeaveScript(
  clip: ClawdClip,
  currentScript: Step[],
  start: number,
  tick: number,
): { empty: boolean; steps: Step[] } {
  const empty = !currentScript.length;
  let lead: Step[];
  if (empty) {
    lead = exitLead(clip);
  } else {
    lead = currentScript.map((step) => ({ ...step }));
    if (lead[0].holds) lead[0].ticks = tick + 1 - start;
    switch (clip.exit.kind) {
      case "cycle-end":
        if (currentScript[0].holds) lead = [lead[0]];
        break;
      case "any-frame":
        lead = [lead[0]];
        break;
      case "through": {
        const targetFrame: ClawdFrame = { name: clip.sprite, index: clip.exit.frame };
        const at = lead.findIndex((step) => sameFrame(step.frame, targetFrame));
        lead = at >= 0 ? lead.slice(0, at + 1) : [...lead, ...exitLead(clip)];
        break;
      }
    }
    lead = lead.map((step, at) =>
      at > 0 && step.holds ? { ...step, ticks: clip.ticks } : step,
    );
  }
  lead = lead.map((step, at) => ({
    ...step,
    sign: at > 0 || empty ? undefined : step.sign,
    holds: false,
    endsCycle: false,
  }));
  return { empty, steps: [...lead, ...outroSteps(clip)] };
}

export function gazeSectorOf(aim: readonly [number, number]): number | null {
  if (Math.hypot(aim[0], aim[1]) < 0.08) return null;
  const angle = Math.atan2(-aim[1], aim[0]);
  const turns =
    Math.sign(angle) * Math.floor(Math.abs(angle / (Math.PI / 4)) + 0.5);
  return ((turns % 8) + 8) % 8;
}

export function gazeFrameForSector(sector: number): ClawdFrame {
  return {
    name: "LookingAroundEyesOnly",
    index: clawdClips.gaze[sector % clawdClips.gaze.length],
  };
}

export function projectPicture(
  step: Step,
  canonical: (frame: ClawdFrame) => ClawdFrame,
  badge: BotSign | undefined,
  subagents: boolean,
): SpritePicture | null {
  if (!step.frame) return null;
  const frame = canonical(step.frame);
  const sign = shownSign(step.sign ?? null, badge ?? null);
  return {
    name: frame.name,
    index: frame.index,
    offsetX: step.offset.x,
    offsetY: step.offset.y,
    ...(sign ? { sign } : {}),
    ...(subagents && step.mini !== undefined ? { mini: step.mini } : {}),
    mirrored: step.mirrored ?? false,
  };
}

export function computeSwitchTick(
  kind: string,
  shownExitKind: ClawdClip["exit"]["kind"] | null,
  script: Step[],
  start: number,
  tick: number,
  picture: SpritePicture | null,
  canonicalStanding: ClawdFrame,
): number {
  if (
    kind === "resting" ||
    kind === "visit" ||
    kind === "greeting" ||
    kind === "gazing" ||
    kind === "card" ||
    kind === "at-card"
  ) {
    return tick;
  }
  if (kind === "looping") {
    if (
      script[0].holds ||
      shownExitKind === "any-frame" ||
      sameFrame(picture, canonicalStanding)
    ) {
      return tick + 1;
    }
    let end = start;
    for (const step of script) {
      end += step.ticks;
      if (step.endsCycle) break;
    }
    return end;
  }
  return script.reduce(
    (time, step) => (Number.isFinite(step.ticks) ? time + step.ticks : time),
    start,
  );
}

export const samePicture = (
  a: SpritePicture | null,
  b: SpritePicture | null,
) => JSON.stringify(a) === JSON.stringify(b);

export const STANDING_FRAME = standing;
