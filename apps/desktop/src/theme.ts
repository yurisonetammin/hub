import type { HudSnapshot, MotionLevel, ThemePreset } from "./types";
import type { ResolvedAppearance } from "./appearance";
import { lightPresetSurface } from "./appearance";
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
    rgb: "20, 20, 22",
    border: "rgba(255, 255, 255, 0.12)",
    swatch: "#1c1c1e",
    accentHex: "#0a84ff",
  },
  cyber: {
    label: "赛博霓虹",
    rgb: "14, 18, 30",
    border: "rgba(34, 211, 238, 0.32)",
    swatch: "#164e63",
    accentHex: "#22d3ee",
  },
  slate: {
    label: "冷灰极简",
    rgb: "28, 28, 30",
    border: "rgba(255, 255, 255, 0.14)",
    swatch: "#2c2c2e",
    accentHex: "#98989d",
  },
  warm: {
    label: "暖棕护眼",
    rgb: "28, 24, 22",
    border: "rgba(245, 158, 11, 0.30)",
    swatch: "#451a03",
    accentHex: "#f59e0b",
  },
};

export function surfaceRgba(
  theme: ThemePreset,
  opacity: number,
  appearance: ResolvedAppearance = "dark",
  bounds?: readonly [number, number],
): string {
  if (appearance === "light") {
    return lightPresetSurface(theme, opacity, bounds).bg;
  }
  const t = THEME_PRESETS[theme] ?? THEME_PRESETS.obsidian;
  const [min, max] = bounds ?? [0.65, 0.98];
  const clamped = Math.max(min, Math.min(max, opacity));
  return `rgba(${t.rgb}, ${clamped})`;
}

export function surfaceBorder(
  theme: ThemePreset,
  appearance: ResolvedAppearance = "dark",
): string {
  if (appearance === "light") {
    return lightPresetSurface(theme, 0.92).border;
  }
  return (THEME_PRESETS[theme] ?? THEME_PRESETS.obsidian).border;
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
