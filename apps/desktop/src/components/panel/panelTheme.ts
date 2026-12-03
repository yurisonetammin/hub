import type { CSSProperties } from "react";
import { DollarSign, Flame, Gauge, Percent, Sigma } from "lucide-react";
import { formatQuotaDuration } from "../../quota";
import type { PanelDensity } from "../../types";

export type PanelMeasure = "quota" | "burn" | "tokens" | "consumed" | "cost";

export interface PanelPalette {
  text: string;
  secondary: string;
  tertiary: string;
  divider: string;
  track: string;
  card: string;
  selected: string;
  accent: string;
  ok: string;
  warning: string;
  critical: string;
  okText: string;
  warningText: string;
  criticalText: string;
}

const DARK_PANEL: PanelPalette = {
  text: "#f5f5f7",
  secondary: "#98989d",
  tertiary: "#6e6e73",
  divider: "rgba(255, 255, 255, 0.10)",
  track: "rgba(255, 255, 255, 0.12)",
  card: "rgba(255, 255, 255, 0.05)",
  selected: "rgba(255, 255, 255, 0.14)",
  accent: "#0a84ff",
  ok: "#3ddc84",
  warning: "#ffd23f",
  critical: "#ff453a",
  okText: "#3ddc84",
  warningText: "#ffd23f",
  criticalText: "#ff453a",
};

const LIGHT_PANEL: PanelPalette = {
  text: "#1c1c1e",
  secondary: "#6e6e73",
  tertiary: "#8e8e93",
  divider: "rgba(0, 0, 0, 0.08)",
  track: "rgba(0, 0, 0, 0.10)",
  card: "rgba(0, 0, 0, 0.04)",
  selected: "rgba(0, 0, 0, 0.10)",
  accent: "#007aff",
  ok: "#1f9d4c",
  warning: "#c08000",
  critical: "#ff3b30",
  okText: "#1e7e34",
  warningText: "#946300",
  criticalText: "#d70015",
};

export function getPanelPalette(light: boolean): PanelPalette {
  return light ? LIGHT_PANEL : DARK_PANEL;
}

export interface DensitySpec {
  section: number;
  block: number;
  row: number;
  session: number;
  cardPadding: string;
}

export const DENSITY_METRICS: Record<PanelDensity, DensitySpec> = {
  comfortable: {
    section: 12,
    block: 10,
    row: 6,
    session: 8,
    cardPadding: "10px 12px",
  },
  normal: {
    section: 8,
    block: 7,
    row: 4,
    session: 6,
    cardPadding: "8px 10px",
  },
  compact: {
    section: 5,
    block: 4,
    row: 2,
    session: 4,
    cardPadding: "6px 8px",
  },
};

export function panelCardStyle(
  colors: PanelPalette,
  density: DensitySpec = DENSITY_METRICS.normal,
): CSSProperties {
  return {
    background: colors.card,
    boxShadow: `inset 0 0 0 1px ${colors.divider}`,
    borderRadius: 10,
    padding: density.cardPadding,
  };
}

export const PANEL_MEASURES: readonly {
  key: PanelMeasure;
  labelKey: string;
  icon: typeof Percent;
}[] = [
  { key: "quota", labelKey: "hover.metric_quota", icon: Percent },
  { key: "burn", labelKey: "hover.metric_burn_rate", icon: Flame },
  { key: "tokens", labelKey: "hover.metric_reply_rate", icon: Gauge },
  { key: "consumed", labelKey: "hover.metric_tokens_used", icon: Sigma },
  { key: "cost", labelKey: "hover.metric_estimated_cost", icon: DollarSign },
];

export function orderByList<T extends { key: string }>(
  items: T[],
  order: readonly string[],
): T[] {
  const rank = new Map(order.map((key, index) => [key, index]));
  return [...items].sort(
    (a, b) => (rank.get(a.key) ?? Infinity) - (rank.get(b.key) ?? Infinity),
  );
}

/** Shortens long emails/labels from the middle while preserving domain context. */
export function middleTruncate(text: string, maxLen = 28): string {
  if (text.length <= maxLen) return text;
  const keep = Math.max(6, Math.floor((maxLen - 1) / 2));
  return `${text.slice(0, keep)}…${text.slice(text.length - keep)}`;
}

export function formatResetCountdown(
  resetsAtMs: number | null,
  now: number,
  expiredLabel: string,
): string {
  if (resetsAtMs == null || !Number.isFinite(resetsAtMs)) return "—";
  const diff = resetsAtMs - now;
  if (diff <= 0) return expiredLabel;
  if (diff < 60_000) return "<1m";
  return formatQuotaDuration(diff) ?? "<1m";
}

export function formatReadAgo(
  atMs: number,
  now: number,
  t: (key: string, vars?: Record<string, string | number>) => string,
): string {
  const secs = Math.max(0, Math.floor((now - atMs) / 1000));
  if (secs < 60) return t("ledger.time_now");
  const mins = Math.floor(secs / 60);
  if (mins < 60) return t("ledger.time_min", { n: mins });
  const hours = Math.floor(mins / 60);
  if (hours < 24) return t("ledger.time_hour", { n: hours });
  return t("ledger.time_day", { n: Math.floor(hours / 24) });
}

export function formatMoney(
  amount: number,
  currency: string | null | undefined,
): string {
  const code = (currency ?? "USD").toUpperCase();
  const formatted = amount.toLocaleString(undefined, {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });
  if (code === "CNY" || code === "RMB") return `¥${formatted}`;
  if (code === "USD") return `$${formatted}`;
  if (code === "EUR") return `€${formatted}`;
  return `${formatted} ${code}`;
}

export const AGENT_CHART_DARK = [
  "#c084fc",
  "#60a5fa",
  "#2dd4bf",
  "#fb923c",
  "#f472b6",
  "#a3e635",
];

export const AGENT_CHART_LIGHT = [
  "#9333ea",
  "#2563eb",
  "#0d9488",
  "#ea580c",
  "#db2777",
  "#4d7c0f",
];

export function chartSeriesColor(index: number, light: boolean): string {
  const list = light ? AGENT_CHART_LIGHT : AGENT_CHART_DARK;
  return list[((index % list.length) + list.length) % list.length];
}
