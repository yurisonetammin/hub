// Tiered frame pacing grid (24 / 12 / 6 fps) and deterministic SplitMix64 PRNG.
import type { BotPaceTier } from "./types";

export const BOT_FPS = {
  lively: 24,
  following: 12,
  calm: 6,
  still: 0,
} as const;

export const BotPace = {
  lively: 1 / BOT_FPS.lively,
  following: 1 / BOT_FPS.following,
  calm: 1 / BOT_FPS.calm,
  slack: 0.004,
  next(now: number, pace: number): number {
    return (Math.floor((now + this.slack) / pace) + 1) * pace;
  },
  frame(time: number, now: number): number {
    return Math.max(
      this.next(now, this.lively),
      Math.ceil((time - this.slack) / this.lively) * this.lively,
    );
  },
  onFrame(now: number): number {
    const frame = Math.round(now / this.lively) * this.lively;
    return Math.abs(frame - now) <= this.slack ? frame : now;
  },
  tierInterval(tier: BotPaceTier): number | null {
    if (tier === "still") return null;
    if (tier === "lively") return this.lively;
    if (tier === "following") return this.following;
    return this.calm;
  },
};

export class SplitMix {
  state: bigint;
  constructor(
    seed: bigint | number = BigInt(
      Math.floor(Math.random() * Number.MAX_SAFE_INTEGER),
    ),
  ) {
    this.state = BigInt.asUintN(64, BigInt(seed));
  }
  next(): bigint {
    this.state = BigInt.asUintN(64, this.state + 0x9e3779b97f4a7c15n);
    let z = this.state;
    z = BigInt.asUintN(64, (z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n);
    z = BigInt.asUintN(64, (z ^ (z >> 27n)) * 0x94d049bb133111ebn);
    return z ^ (z >> 31n);
  }
  unit(): number {
    return Number(this.next() >> 11n) / 2 ** 53;
  }
}
