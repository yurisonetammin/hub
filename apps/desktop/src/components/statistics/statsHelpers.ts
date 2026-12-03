import type { ResolvedLanguage } from "../../i18n";
import type {
  AgentUsageDetail,
  HudSnapshot,
  LedgerRange,
  StatisticsResponse,
  TokenBreakdown,
} from "../../types";

export { agentColor, arcPath, heatColor, modelColor, smoothPath } from "./statsTheme";

export function pickLang(
  lang: ResolvedLanguage,
  zh: string,
  en: string,
  ja?: string,
): string {
  if (lang === "zh-CN") return zh;
  if (lang === "ja") return ja ?? en;
  return en;
}

export function localeTag(lang: ResolvedLanguage): string {
  if (lang === "zh-CN") return "zh-CN";
  if (lang === "ja") return "ja-JP";
  return "en-US";
}

/** Compact token format matching Agent HUD 0.7.1: "122M", "3.0M", "77M", "48K", "1.3K". */
export function compactTokens(value: number): string {
  const n = Math.max(0, value);
  if (n >= 1_000_000_000) {
    const v = n / 1_000_000_000;
    return `${v >= 10 ? Math.round(v) : v.toFixed(1)}B`;
  }
  if (n >= 1_000_000) {
    const v = n / 1_000_000;
    return `${v >= 10 ? Math.round(v) : v.toFixed(1)}M`;
  }
  if (n >= 1_000) {
    const v = n / 1_000;
    return `${v >= 10 ? Math.round(v) : v.toFixed(1)}K`;
  }
  return `${Math.round(n)}`;
}

export function fmtMoney(value: number, currency: "USD" | "CNY" = "USD"): string {
  const sym = currency === "CNY" ? "¥" : "$";
  const abs = Math.abs(value);
  if (abs === 0) return `${sym}0.00`;
  if (abs < 0.01) return `<${sym}0.01`;
  if (abs >= 1000) return `${sym}${abs.toLocaleString(undefined, { maximumFractionDigits: 0 })}`;
  return `${sym}${abs.toFixed(2)}`;
}

export function fmtDualCost(usd: number, cny: number, sep = " + "): string {
  const hasUsd = usd > 0.0005;
  const hasCny = cny > 0.0005;
  if (hasUsd && hasCny) return `${fmtMoney(usd, "USD")}${sep}${fmtMoney(cny, "CNY")}`;
  if (hasCny) return fmtMoney(cny, "CNY");
  return fmtMoney(usd, "USD");
}

export function fmtPercentDelta(
  current: number,
  previous: number | null | undefined,
): { text: string; dir: "up" | "down" | "flat" } | null {
  if (previous == null || !Number.isFinite(previous) || previous <= 0) return null;
  const ratio = (current - previous) / previous;
  const pct = Math.round(ratio * 100);
  if (pct === 0) return { text: "±0%", dir: "flat" };
  return {
    text: `${pct > 0 ? "↑" : "↓"} ${Math.abs(pct)}%`,
    dir: pct > 0 ? "up" : "down",
  };
}

export function fmtPointDelta(
  currentRate: number,
  previousRate: number | null | undefined,
  lang: ResolvedLanguage,
): string | null {
  if (previousRate == null || !Number.isFinite(previousRate)) return null;
  const diff = (currentRate - previousRate) * 100;
  const arrow = diff >= 0 ? "↑" : "↓";
  const unit = pickLang(lang, "个百分点", "pts", "pt");
  return `${arrow} ${Math.abs(diff).toFixed(1)} ${unit}`;
}

export function rangeSpanDays(fromMs: number, toMs: number): number {
  return Math.max(1 / 24, (toMs - fromMs) / 86_400_000);
}

export function rangePeriodLabel(
  range: LedgerRange,
  selectedDay: string | null,
  lang: ResolvedLanguage,
): string {
  if (selectedDay) return pickLang(lang, "1 天", "1d", "1日");
  switch (range) {
    case "today":
      return pickLang(lang, "1 天", "1d", "1日");
    case "last7d":
      return pickLang(lang, "7 天", "7d", "7日");
    case "last30d":
      return pickLang(lang, "30 天", "30d", "30日");
    case "last90d":
      return pickLang(lang, "90 天", "90d", "90日");
    case "last1y":
      return pickLang(lang, "1 年", "1y", "1年");
  }
}

export function tokenCacheHit(tokens: TokenBreakdown): number | null {
  const denom = tokens.input + tokens.cache_write + tokens.cache_read;
  return denom > 0 ? tokens.cache_read / denom : null;
}

export function localDateKey(ms: number): string {
  const d = new Date(ms);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

export function parseLocalDate(dateStr: string): Date {
  const [y, m, d] = dateStr.split("-").map((n) => Number.parseInt(n, 10));
  return new Date(y || 2026, (m || 1) - 1, d || 1, 0, 0, 0, 0);
}

export function fmtLocalizedDate(
  dateStr: string,
  lang: ResolvedLanguage,
  opts: { withYear?: boolean; withWeekday?: boolean } = {},
): string {
  const d = parseLocalDate(dateStr);
  return d.toLocaleDateString(localeTag(lang), {
    year: opts.withYear ? "numeric" : undefined,
    month: "short",
    day: "numeric",
    weekday: opts.withWeekday ? "short" : undefined,
  });
}

export interface PlanRoiSummary {
  priceUsd: number;
  valueUsd: number;
  ratio: number;
  monthlyUsd: number;
  subscribedAgents: Set<string>;
}

/** Computes aggregate subscription ROI across priced plans for the shown range. */
export function computePlanRoi(
  snapshot: HudSnapshot,
  data: StatisticsResponse | null,
  selectedAgent: string | null,
): PlanRoiSummary | null {
  const analytics = snapshot.account_analytics?.accounts;
  if (!analytics) return null;

  const accounts = snapshot.accounts.filter(
    (acc) => !acc.id.startsWith("relay:") && (!selectedAgent || acc.agent === selectedAgent),
  );
  const priced = accounts
    .map((acc) => ({ acc, pv: analytics[acc.id]?.plan_value ?? null }))
    .filter(
      (item): item is { acc: (typeof accounts)[number]; pv: NonNullable<typeof item.pv> } =>
        item.pv != null && item.pv.monthly_usd > 0,
    );
  if (priced.length === 0) return null;

  const days = data ? rangeSpanDays(data.from_ms, data.to_ms) : 30;
  const detailByAgent = new Map<string, AgentUsageDetail>(
    (data?.agent_details ?? []).map((d) => [d.agent, d]),
  );
  const countByAgent = new Map<string, number>();
  for (const { acc } of priced) {
    countByAgent.set(acc.agent, (countByAgent.get(acc.agent) ?? 0) + 1);
  }

  let monthlyUsd = 0;
  let priceUsd = 0;
  let valueUsd = 0;
  const subscribedAgents = new Set<string>();

  for (const { acc, pv } of priced) {
    subscribedAgents.add(acc.agent);
    monthlyUsd += pv.monthly_usd;
    const rangePrice = (pv.monthly_usd * days) / 30;
    priceUsd += rangePrice;
    const singlePlanForAgent = (countByAgent.get(acc.agent) ?? 0) === 1;
    const detail = detailByAgent.get(acc.agent);
    if (data && singlePlanForAgent && detail) {
      valueUsd += detail.cost_usd;
    } else {
      valueUsd += (pv.api_value_usd * days) / 30;
    }
  }

  if (priceUsd <= 0) return null;
  return {
    priceUsd,
    valueUsd,
    ratio: valueUsd / priceUsd,
    monthlyUsd,
    subscribedAgents,
  };
}

export function downloadJsonFile(filename: string, payload: unknown): void {
  const json = JSON.stringify(payload, null, 2);
  const blob = new Blob([json], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  document.body.removeChild(link);
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}
