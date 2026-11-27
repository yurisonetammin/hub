import type { HudSnapshot, MotionLevel, ThemePreset } from "./types";
import { STATUS_META } from "./components/AgentBadge";
import { quotaGlowMetric } from "./quota";

export interface ThemeTokens {
  label: string;
  rgb: string;
  border: string;
  swatch: string;
  accentHex: string;
}

export const THEME_PRESETS: Record<ThemePreset, ThemeTokens> = {
  obsidian: {
    label: "极夜黑曜",
    rgb: "9, 13, 24",
    border: "rgba(100, 116, 139, 0.35)",
    swatch: "#0f172a",
    accentHex: "#38bdf8",
  },
  cyber: {
    label: "赛博霓虹",
    rgb: "11, 14, 34",
    border: "rgba(34, 211, 238, 0.38)",
    swatch: "#164e63",
    accentHex: "#22d3ee",
  },
  slate: {
    label: "冷灰极简",
    rgb: "24, 29, 40",
    border: "rgba(148, 163, 184, 0.35)",
    swatch: "#334155",
    accentHex: "#94a3b8",
  },
  warm: {
    label: "暖棕护眼",
    rgb: "28, 22, 20",
    border: "rgba(245, 158, 11, 0.32)",
    swatch: "#451a03",
    accentHex: "#f59e0b",
  },
};

export function surfaceRgba(theme: ThemePreset, opacity: number): string {
  const t = THEME_PRESETS[theme] ?? THEME_PRESETS.obsidian;
  const clamped = Math.max(0.65, Math.min(0.98, opacity));
  return `rgba(${t.rgb}, ${clamped})`;
}

export function resolveQuotaColor(
  budgetRatio: number,
  warnPct: number,
  dangerPct: number
): string {
  const pct = budgetRatio * 100;
  if (pct >= dangerPct) return "#fb7185"; // rose
  if (pct >= warnPct) return "#f59e0b"; // amber
  return "#34d399"; // emerald
}

export function resolveGlowColor(snapshot: HudSnapshot, ratio = quotaGlowMetric(snapshot).ratio): {
  color: string;
  shouldPulse: boolean;
} {
  const { config, approvals, sessions } = snapshot;
  const hasHighRisk = approvals.some((a) => a.risk_level === "high");
  const topStatus =
    approvals.length > 0
      ? "waiting_approval"
      : sessions.length > 0
      ? sessions[0].status
      : "idle";

  const statusColor = hasHighRisk
    ? "#fb7185"
    : STATUS_META[topStatus].glowColor;
  const quotaColor = resolveQuotaColor(
    ratio,
    config.glow_warn_pct,
    config.glow_danger_pct
  );

  if (config.glow_mode === "status") {
    return {
      color: statusColor,
      shouldPulse:
        hasHighRisk ||
        topStatus === "waiting_approval" ||
        topStatus === "running",
    };
  }

  if (config.glow_mode === "quota") {
    return {
      color: quotaColor,
      shouldPulse: ratio * 100 >= config.glow_danger_pct,
    };
  }

  // hybrid: urgent approval/running status wins, otherwise reflects quota threshold band
  if (hasHighRisk || topStatus === "waiting_approval" || topStatus === "running") {
    return { color: statusColor, shouldPulse: true };
  }
  return {
    color: quotaColor,
    shouldPulse: ratio * 100 >= config.glow_danger_pct,
  };
}

export function motionPulseClass(level: MotionLevel): string {
  if (level === "reduced") return "";
  if (level === "subtle") return "hud-glow-subtle";
  return "hud-glow-pulse";
}
