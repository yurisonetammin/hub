import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import type { HudSnapshot, LedgerRange, StatisticsResponse } from "../../types";
import { TrendSparkline } from "./Sparkline";
import {
  compactTokens,
  computePlanRoi,
  fmtMoney,
  fmtPercentDelta,
  fmtPointDelta,
  pickLang,
  rangePeriodLabel,
  rangeSpanDays,
  tokenCacheHit,
} from "./statsHelpers";

export interface FiguresRowProps {
  snapshot: HudSnapshot;
  data: StatisticsResponse | null;
  range: LedgerRange;
  selectedDay: string | null;
  selectedAgent: string | null;
  light: boolean;
}

function FigureCard({
  label,
  value,
  suffix,
  subtitle,
  hint,
  series,
  loading,
  light,
}: {
  label: string;
  value: string;
  suffix?: string | null;
  subtitle: ReactNode;
  hint?: string;
  series: (number | null)[];
  loading: boolean;
  light: boolean;
}) {
  return (
    <div
      className="hud-settings-card grid min-w-0 gap-1 px-4 py-3"
      style={{ gridTemplateRows: "auto auto auto 28px" }}
      title={hint}
    >
      <span
        className="truncate text-[12px]"
        style={{ color: "var(--hud-text-muted)" }}
      >
        {label}
      </span>

      <div className="flex items-baseline gap-1.5 min-w-0 overflow-hidden">
        {loading ? (
          <span
            className="inline-block h-[26px] w-24 rounded-md animate-pulse"
            style={{ background: "var(--hud-meter-track)" }}
          />
        ) : (
          <>
            <span className="truncate text-[24px] font-semibold leading-[30px] tracking-tight hud-tabular">
              {value}
            </span>
            {suffix && (
              <span
                className="shrink-0 text-[12.5px] font-medium hud-tabular"
                style={{ color: "var(--hud-text-secondary)" }}
              >
                {suffix}
              </span>
            )}
          </>
        )}
      </div>

      <span
        className="min-h-[15px] truncate text-[11px] leading-[15px] hud-tabular"
        style={{ color: "var(--hud-text-muted)" }}
      >
        {loading ? (
          <span
            className="inline-block h-2.5 w-28 rounded animate-pulse"
            style={{ background: "var(--hud-meter-track)" }}
          />
        ) : (
          subtitle
        )}
      </span>

      {loading ? (
        <div
          className="mt-1 h-[22px] w-full rounded animate-pulse"
          style={{ background: "var(--hud-meter-track)" }}
        />
      ) : (
        <TrendSparkline values={series} light={light} height={28} />
      )}
    </div>
  );
}

export function FiguresRow({
  snapshot,
  data,
  range,
  selectedDay,
  selectedAgent,
  light,
}: FiguresRowProps) {
  const { t, resolvedLang } = useI18n();
  const loading = !data;
  const buckets = data?.buckets ?? [];
  const prev = data?.previous ?? null;
  const days = data ? rangeSpanDays(data.from_ms, data.to_ms) : 30;
  const period = rangePeriodLabel(range, selectedDay, resolvedLang);
  const vsLabel = t("stats.delta_vs_prev", { period });

  const vsDelta = (cur: number, prevVal: number | null | undefined) => {
    const d = fmtPercentDelta(cur, prevVal);
    return d ? `${vsLabel} ${d.text}` : null;
  };

  const dailyCaption = (amount: string) =>
    days > 1.2
      ? pickLang(resolvedLang, `约 ${amount} / 天`, `≈ ${amount} / day`, `約 ${amount} / 日`)
      : null;

  // 1. Tokens
  const tokens = data?.selected_tokens ?? 0;
  const tokensSub =
    vsDelta(tokens, prev?.selected_tokens) ?? dailyCaption(compactTokens(tokens / Math.max(1, days)));

  // 2. API list value (dual currency USD + CNY)
  const usdOnly = data?.cost_usd_only ?? 0;
  const cnyOnly = data?.cost_cny_only ?? 0;
  const hasUsd = usdOnly > 0.0005;
  const hasCny = cnyOnly > 0.0005;
  const apiMain = hasUsd
    ? fmtMoney(usdOnly, "USD")
    : hasCny
      ? fmtMoney(cnyOnly, "CNY")
      : "$0.00";
  const apiSuffix = hasUsd && hasCny ? `+ ${fmtMoney(cnyOnly, "CNY")}` : null;
  const fx = snapshot.config.fx_cny_per_usd || 7.2;
  const prevUnifiedCost = prev ? prev.cost_usd + prev.cost_cny / fx : null;
  const apiSub =
    vsDelta(data?.totals.cost_usd ?? 0, prevUnifiedCost) ??
    dailyCaption(fmtMoney((data?.totals.cost_usd ?? 0) / Math.max(1, days), "USD"));

  // 3. Plan ROI
  const planRoi = computePlanRoi(snapshot, data, selectedAgent);
  const bucketDays = Math.max(1 / 96, (data?.bucket_minutes ?? 1440) / 1440);
  const planSeries = buckets.map((b) => {
    if (!planRoi || planRoi.monthlyUsd <= 0) return null;
    const totalSel = b.selected_tokens;
    if (totalSel <= 0) return 0;
    let subTokens = 0;
    for (const [ag, tok] of Object.entries(b.by_agent)) {
      if (planRoi.subscribedAgents.has(ag)) subTokens += tok;
    }
    const subCost = b.cost_usd * (subTokens / totalSel);
    return subCost / ((planRoi.monthlyUsd * bucketDays) / 30);
  });
  const planValText = planRoi
    ? `${planRoi.ratio >= 10 ? Math.round(planRoi.ratio) : planRoi.ratio.toFixed(1)}×`
    : "—";
  const planSub = planRoi
    ? pickLang(
        resolvedLang,
        `${fmtMoney(planRoi.priceUsd, "USD")} 订阅换来 ${fmtMoney(planRoi.valueUsd, "USD")}`,
        `${fmtMoney(planRoi.valueUsd, "USD")} on ${fmtMoney(planRoi.priceUsd, "USD")} of plans`,
        `${fmtMoney(planRoi.priceUsd, "USD")} 契約で ${fmtMoney(planRoi.valueUsd, "USD")} 相当`,
      )
    : pickLang(resolvedLang, "暂无已定价订阅", "No priced subscription", "定額プランなし");

  // 4. Sessions
  const sessions = data?.session_count ?? 0;
  const sessionsSub =
    vsDelta(sessions, prev?.session_count) ??
    dailyCaption((sessions / Math.max(1, days)).toFixed(1));

  // 5. Cache hit rate
  const hitRate = data?.totals.cache_hit_rate ?? 0;
  const hitDelta = fmtPointDelta(hitRate, prev?.cache_hit_rate, resolvedLang);
  const hitSub = hitDelta
    ? `${vsLabel} ${hitDelta}`
    : data
      ? `${compactTokens(data.totals.tokens.cache_read)} ${t("ledger.tok_cache_read")}`
      : null;

  return (
    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-5">
      <FigureCard
        label={t("stats.kpi_tokens")}
        value={compactTokens(tokens)}
        subtitle={tokensSub ?? "—"}
        series={buckets.map((b) => b.selected_tokens)}
        loading={loading}
        light={light}
      />
      <FigureCard
        label={t("stats.kpi_api_value")}
        value={apiMain}
        suffix={apiSuffix}
        subtitle={apiSub ?? "—"}
        series={buckets.map((b) => b.cost_usd)}
        loading={loading}
        light={light}
      />
      <FigureCard
        label={t("stats.kpi_plan_roi")}
        value={planValText}
        subtitle={planSub}
        series={planSeries}
        loading={loading}
        light={light}
      />
      <FigureCard
        label={t("stats.kpi_sessions")}
        value={sessions.toLocaleString()}
        subtitle={sessionsSub ?? "—"}
        series={buckets.map((b) => b.calls)}
        loading={loading}
        light={light}
      />
      <FigureCard
        label={t("stats.kpi_cache_hit")}
        value={`${(hitRate * 100).toFixed(1)}%`}
        subtitle={hitSub ?? "—"}
        series={buckets.map((b) => tokenCacheHit(b.tokens))}
        loading={loading}
        light={light}
      />
    </div>
  );
}
