import type { NotifyKind } from "./types";

let audioCtx: AudioContext | null = null;

function getCtx(): AudioContext | null {
  if (typeof window === "undefined") return null;
  const Ctor =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!Ctor) return null;
  if (!audioCtx) {
    try {
      audioCtx = new Ctor();
    } catch {
      return null;
    }
  }
  if (audioCtx.state === "suspended") {
    void audioCtx.resume().catch(() => {});
  }
  return audioCtx;
}

function playTone(freq: number, delaySec: number, durationSec: number, gainPeak: number) {
  const ctx = getCtx();
  if (!ctx) return;

  const start = ctx.currentTime + delaySec;
  const osc = ctx.createOscillator();
  const gain = ctx.createGain();

  osc.type = "sine";
  osc.frequency.setValueAtTime(freq, start);

  gain.gain.setValueAtTime(0.0001, start);
  gain.gain.exponentialRampToValueAtTime(gainPeak, start + 0.015);
  gain.gain.exponentialRampToValueAtTime(0.0001, start + durationSec);

  osc.connect(gain);
  gain.connect(ctx.destination);
  osc.start(start);
  osc.stop(start + durationSec + 0.02);
}

export function playChime(kind: NotifyKind, highRisk = false) {
  try {
    if (kind === "approval_requested") {
      if (highRisk) {
        playTone(880, 0, 0.11, 0.08);
        playTone(660, 0.12, 0.11, 0.08);
        playTone(880, 0.24, 0.14, 0.08);
      } else {
        playTone(587.33, 0, 0.12, 0.06);
        playTone(880, 0.1, 0.16, 0.06);
      }
    } else if (kind === "session_done" || kind === "quota_early_reset") {
      playTone(523.25, 0, 0.1, 0.05);
      playTone(659.25, 0.09, 0.1, 0.05);
      playTone(783.99, 0.18, 0.16, 0.05);
    } else {
      playTone(349.23, 0, 0.15, 0.07);
      playTone(293.66, 0.14, 0.2, 0.07);
    }
  } catch {
    // Ignore audio errors if device/context is locked
  }
}
