// 12fps Clawd sprite clip sequencer owning intro, loop, outro, shots, and gaze.
import type { SpritePicture } from "./clawd";
import type { BotSign } from "./bot-state";
import { cycle, frameStep, introSteps, stepsOf, type Shown, type Step } from "./clawd-script";
import {
  clawdClips,
  isClawdAttention,
  type ClawdCard,
  type ClawdEvent,
  type ClawdFrame,
  type ClawdLook,
  type ClawdVisit,
} from "./clawd-clips";
import {
  STANDING_FRAME,
  buildLeaveScript,
  computeSwitchTick,
  gazeFrameForSector,
  gazeSectorOf,
  projectPicture,
  samePicture,
} from "./clawd-player-ops";

type Activity =
  | { kind: "resting" | "visit" | "greeting" | "gazing" | "card" | "at-card" }
  | { kind: "entering" | "looping" | "leaving"; shown: Shown }
  | { kind: "event"; event: ClawdEvent; resume: Shown | null };

const tickAt = (time: number) => Math.floor((time + 0.004) * 12);

export class ClawdPlayer {
  readonly clips = clawdClips;
  readonly restMode: "logo" | "standing";
  private canonical = (frame: ClawdFrame) => frame;
  target: ClawdLook | null = null;
  subagents = false;
  pendingEvent: ClawdEvent | null = null;
  badge: BotSign | undefined;
  private hovered = false;
  private sector: number | null = null;
  private activity: Activity = { kind: "resting" };
  private script: Step[];
  private start = 0;
  private tick = 0;
  private cameInAt: number | null = null;
  private showing: boolean;
  private appearanceSince = 0;

  constructor(rest: "logo" | "standing") {
    this.restMode = rest;
    this.script = [this.restStep()];
    this.showing = this.restMode === "standing";
  }
  get picture(): SpritePicture | null {
    return projectPicture(this.script[0], this.canonical, this.badge, this.subagents);
  }
  get appearanceChangedAt() { return this.appearanceSince; }
  setCanonical(canonical: (frame: ClawdFrame) => ClawdFrame) { this.canonical = canonical; }
  get due(): number { return this.nextChange() ?? Infinity; }
  get shown(): ClawdLook | null { return "shown" in this.activity ? this.activity.shown.look : null; }
  get playing(): ClawdEvent | null { return this.activity.kind === "event" ? this.activity.event : null; }
  get switchPoint() { return this.switchTick / 12; }
  get atSwitchPoint() { return this.switchTick <= this.tick + 1; }
  private get switchTick() {
    const exitKind = "shown" in this.activity ? this.activity.shown.clip.exit.kind : null;
    return computeSwitchTick(
      this.activity.kind,
      exitKind,
      this.script,
      this.start,
      this.tick,
      this.picture,
      this.canonical(STANDING_FRAME),
    );
  }
  show(look: ClawdLook | null, time: number, subagents = false) {
    const now = this.stepTo(time);
    this.subagents = subagents;
    const activity = this.activity;
    const atCard = activity.kind === "at-card";
    if (look === this.target && !atCard) return;
    this.target = look;
    if (activity.kind === "entering" || activity.kind === "looping") {
      const shown = activity.shown;
      if (look && isClawdAttention(look) && look !== shown.look) this.enter(look, null, now);
      else if (look && this.sameClip(look, shown)) {
        if (activity.kind === "looping" && shown.still !== (look === "retrying")) this.endHold(now);
      } else if (activity.kind === "looping") this.leave(shown, now);
    } else if (activity.kind === "leaving") {
      if (look && isClawdAttention(look)) this.enter(look, null, now);
      else if (look && this.sameClip(look, activity.shown) && !this.script[0].outro) {
        this.activity = { kind: "looping", shown: activity.shown };
        this.script = this.script.filter((s) => !s.outro).map((s) => ({ ...s, sign: activity.shown.clip.sign }));
      }
    } else if (activity.kind === "event") {
      if (look && isClawdAttention(look)) this.enter(look, null, now);
    } else if (look === null) {
      if (atCard) this.rest(now);
    } else {
      this.cameInAt = now;
      this.enter(look, null, now);
    }
  }
  resume(look: ClawdLook, time: number, subagents = false) {
    const now = this.stepTo(time);
    this.target = look;
    this.subagents = subagents;
    this.loop({ look, clip: this.clips.looks[look], still: look === "retrying", epoch: now }, now);
  }
  play(event: ClawdEvent, time: number) {
    const now = this.stepTo(time);
    const activity = this.activity;
    if (activity.kind === "entering") {
      if (this.cameInAt === now && !isClawdAttention(activity.shown.look)) this.playShot(event, null, now);
      else this.pendingEvent = event;
    } else if (activity.kind === "looping") {
      this.pendingEvent = event;
      if (!isClawdAttention(activity.shown.look)) this.endHold(now);
    } else if (activity.kind === "leaving" || activity.kind === "event") {
      this.pendingEvent = event;
    } else {
      this.playShot(event, null, now);
    }
  }
  cancelEvent() { this.pendingEvent = null; }
  visit(visit: ClawdVisit, time: number) {
    const now = this.stepTo(time);
    if (this.activity.kind !== "resting" || this.target !== null || this.pendingEvent !== null) return;
    this.activity = { kind: "visit" };
    this.begin(stepsOf(this.clips.visits[visit]), now);
  }
  greet(time: number) {
    const now = this.stepTo(time);
    this.hovered = true;
    if ((this.activity.kind === "resting" || this.activity.kind === "visit") && this.target === null) {
      this.activity = { kind: "greeting" };
      this.begin(stepsOf(this.clips.greet), now);
    }
  }
  endHover(time: number) {
    const now = this.stepTo(time);
    this.hovered = false;
    if (this.activity.kind === "gazing") this.rest(now);
  }
  look(aim: readonly [number, number], time: number, allowFromRest = false) {
    const now = this.stepTo(time);
    const sector = gazeSectorOf(aim);
    if (sector === null) {
      if (this.activity.kind === "gazing" && !this.hovered) {
        this.sector = null;
        this.rest(now);
      }
      return;
    }
    if (sector === this.sector && this.activity.kind === "gazing") return;
    this.sector = sector;
    if (this.activity.kind === "gazing" || (allowFromRest && this.activity.kind === "resting" && this.target === null)) {
      this.gaze(now);
    }
  }
  card(card: ClawdCard, time: number) {
    const now = this.stepTo(time);
    this.target = null;
    this.pendingEvent = null;
    this.activity = { kind: "card" };
    this.begin(stepsOf(this.clips.cards[card]), now);
  }
  pointAtCard(mirrored: boolean, time: number) {
    this.holdAtCard(frameStep(this.clips.pointsAtCard, { ticks: Infinity, holds: true, mirrored }), time);
  }
  standAtCard(look: ClawdLook, time: number) {
    const clip = this.clips.looks[look];
    const first = clip.loop[0];
    const held = clip.sign === undefined && first !== undefined
      ? frameStep({ name: clip.sprite, index: first }, { ticks: Infinity, offset: clip.offset, holds: true })
      : frameStep(STANDING_FRAME, { ticks: Infinity, sign: clip.sign, holds: true });
    this.holdAtCard(held, time);
  }
  setBadge(badge: BotSign | undefined, time: number) {
    this.stepTo(time);
    this.badge = badge;
  }
  advance(time: number) {
    this.stepTo(time);
    return this.picture;
  }
  private restStep() {
    return frameStep(this.restMode === "standing" ? STANDING_FRAME : null, { ticks: Infinity, holds: true });
  }
  private stepTo(time: number) {
    const tick = Math.max(this.tick, tickAt(time));
    this.playTo(tick);
    this.tick = tick;
    return tick;
  }
  private playTo(tick: number) {
    while (Number.isFinite(this.script[0].ticks) && this.start + this.script[0].ticks <= tick) {
      this.start += this.script[0].ticks;
      this.script.shift();
      if (!this.script.length) this.proceed(this.start);
    }
  }
  private nextChange(): number | null {
    const picture = this.picture;
    const probe = this.clone();
    for (let at = 0; at < 10000; at++) {
      if (!Number.isFinite(probe.script[0].ticks)) return null;
      const end = probe.start + probe.script[0].ticks;
      probe.playTo(end);
      if (!samePicture(probe.picture, picture)) return end / 12;
    }
    return null;
  }
  private clone() {
    const probe = new ClawdPlayer(this.restMode);
    Object.assign(probe, {
      canonical: this.canonical, target: this.target, subagents: this.subagents,
      pendingEvent: this.pendingEvent, badge: this.badge, hovered: this.hovered,
      sector: this.sector, activity: this.activity,
      script: this.script.map((s) => ({ ...s })),
      start: this.start, tick: this.tick, cameInAt: this.cameInAt,
      showing: this.showing, appearanceSince: this.appearanceSince,
    });
    return probe;
  }
  private sameClip(look: ClawdLook, shown: Shown) {
    return this.clips.looks[look].name === shown.clip.name;
  }
  private begin(steps: Step[], tick: number) {
    this.start = tick;
    this.script = steps;
    if (!steps.length) {
      this.proceed(tick);
      return;
    }
    const showing = steps[0].frame !== null;
    if (showing !== this.showing) {
      this.showing = showing;
      this.appearanceSince = tick / 12;
    }
  }
  private proceed(tick: number) {
    const activity = this.activity;
    if (activity.kind === "entering" || activity.kind === "looping") {
      this.reachSwitch(activity.shown, tick);
    } else if (activity.kind === "leaving") {
      if (this.pendingEvent && !(this.target && isClawdAttention(this.target))) this.playShot(this.pendingEvent, null, tick);
      else if (this.target) this.enter(this.target, activity.shown, tick);
      else this.rest(tick);
    } else if (activity.kind === "event") {
      if (this.pendingEvent && !(this.target && isClawdAttention(this.target))) this.playShot(this.pendingEvent, activity.resume, tick);
      else if (this.target && activity.resume && this.sameClip(this.target, activity.resume)) {
        this.loop({ look: this.target, clip: activity.resume.clip, still: this.target === "retrying", epoch: activity.resume.epoch }, tick);
      } else if (this.target) this.enter(this.target, null, tick);
      else this.rest(tick);
    } else if (activity.kind === "greeting") {
      if (this.hovered) this.gaze(tick);
      else this.rest(tick);
    } else if (activity.kind === "visit" || activity.kind === "card") {
      if (this.target) this.enter(this.target, null, tick);
      else this.rest(tick);
    } else {
      this.rest(tick);
    }
  }
  private reachSwitch(shown: Shown, tick: number) {
    if (this.pendingEvent && !isClawdAttention(shown.look)) {
      this.playShot(this.pendingEvent, shown, tick);
      return;
    }
    if (!this.target || !this.sameClip(this.target, shown)) {
      this.leave(shown, tick);
      return;
    }
    this.loop({ ...shown, look: this.target, still: this.target === "retrying" }, tick);
  }
  private rest(tick: number) {
    this.activity = { kind: "resting" };
    this.begin([this.restStep()], tick);
  }
  private holdAtCard(step: Step, time: number) {
    const now = this.stepTo(time);
    this.activity = { kind: "at-card" };
    this.begin([step], now);
  }
  private gaze(tick: number) {
    this.activity = { kind: "gazing" };
    const frame = this.sector === null ? STANDING_FRAME : gazeFrameForSector(this.sector);
    this.begin([frameStep(frame, { ticks: Infinity, holds: true })], tick);
  }
  private playShot(event: ClawdEvent, resume: Shown | null, tick: number) {
    this.pendingEvent = null;
    this.activity = { kind: "event", event, resume };
    this.begin(stepsOf(this.clips.events[event]), tick);
  }
  private enter(look: ClawdLook, source: Shown | null, tick: number) {
    const clip = this.clips.looks[look];
    const handover = source !== null && source.clip.working && clip.working;
    const frames = handover ? (clip.entry ?? clip.intro) : clip.intro;
    this.activity = { kind: "entering", shown: { look, clip, still: look === "retrying", epoch: null } };
    this.begin(introSteps(clip, frames), tick);
  }
  private loop(shown: Shown, tick: number) {
    const next = { ...shown, epoch: shown.epoch ?? tick };
    this.activity = { kind: "looping", shown: next };
    this.begin(cycle(next, tick), tick);
  }
  private leave(shown: Shown, tick: number) {
    const { empty, steps } = buildLeaveScript(shown.clip, this.script, this.start, tick);
    this.activity = { kind: "leaving", shown };
    if (empty) this.begin(steps, tick);
    else this.script = steps;
  }
  private endHold(tick: number) {
    if (this.activity.kind !== "looping" || !this.script[0].holds) return;
    this.script = [{ ...this.script[0], ticks: tick + 1 - this.start, endsCycle: true }];
  }
}
