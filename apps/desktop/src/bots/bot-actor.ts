// Unified BotActor coordinating both procedural BotMotion and ClawdActor sprite playback.
import { BotMotion } from "./bot-motion";
import { ClawdActor, type ClawdActorFrame } from "./clawd-actor";
import { sameBotState, type BotCue, type BotState } from "./bot-state";
import type { BotForm } from "./bot-form";

export type BotRendererKind = "procedural" | "clawd";

export interface BotActorStep {
  stepped: boolean;
  renderer: BotRendererKind;
  due: number;
  frame: ClawdActorFrame | null;
}

export interface BotActorOptions {
  staysBot?: boolean;
  arrivesAfter?: number;
  awake?: boolean;
}

export class BotActor {
  readonly motion: BotMotion;
  readonly clawd: ClawdActor;
  state: BotState;
  private cue: BotCue | null = null;
  private fitted: BotForm | null = null;
  private renderer: BotRendererKind | null = null;
  private next = 0;
  private frame: ClawdActorFrame | null = null;

  constructor(state: BotState, now: number, options: BotActorOptions = {}) {
    const staysBot = options.staysBot ?? true;
    const awake = options.awake ?? true;
    this.state = state;
    this.motion = new BotMotion();
    this.motion.staysBot = staysBot;
    this.motion.arrivesAfter = options.arrivesAfter ?? 0;
    this.motion.morph = staysBot ? 1 : 0;
    this.clawd = new ClawdActor({
      staysBot,
      arrivesAfter: options.arrivesAfter ?? 0,
      resumes: awake,
      restsHidden: false,
    });
    this.motion.set(state, now);
    if (awake) {
      this.motion.resume(now);
      this.clawd.resume(state, now);
    } else {
      this.clawd.set(state, now);
    }
  }
  get due() {
    return this.next;
  }
  invalidate() {
    this.next = 0;
  }
  selectRenderer(renderer: BotRendererKind) {
    if (renderer !== this.renderer) {
      this.renderer = renderer;
      this.invalidate();
    }
  }
  fit(form: BotForm) {
    if (this.fitted !== form) {
      this.fitted = form;
      this.motion.fit(form.spec);
      this.invalidate();
    }
  }
  set(state: BotState, now: number): boolean {
    if (sameBotState(this.state, state)) return false;
    this.state = state;
    this.motion.set(state, now);
    this.clawd.set(state, now);
    this.invalidate();
    return true;
  }
  playCue(cue: BotCue | null | undefined, now: number): boolean {
    if (!cue || (this.cue?.event === cue.event && this.cue.at === cue.at)) {
      return false;
    }
    this.cue = cue;
    if (now - cue.at <= 3) {
      this.motion.play(cue.event, cue.at);
      this.clawd.playCue(cue, now);
      this.invalidate();
      return true;
    }
    return false;
  }
  step(
    now: number,
    aim: readonly [number, number],
    renderer: BotRendererKind = "procedural",
  ): BotActorStep {
    this.selectRenderer(renderer);
    if (now < this.next - 0.004) {
      return { stepped: false, renderer, due: this.next, frame: this.frame };
    }
    if (renderer === "clawd") {
      this.frame = this.clawd.step(now, aim);
      this.next = this.frame.due;
    } else {
      this.motion.step(now, aim);
      this.next = this.motion.wait === null ? Infinity : now + this.motion.wait;
    }
    return { stepped: true, renderer, due: this.next, frame: this.frame };
  }
}
