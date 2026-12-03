import { useEffect, useMemo, useState } from "react";
import { api } from "../../api";
import { useI18n } from "../../i18n";
import type {
  AgentKind,
  HudSnapshot,
  LedgerRange,
  StatisticsResponse,
} from "../../types";
import { formatCompactTokens } from "../usage-meter";
import {
  DENSITY_METRICS,
  chartSeriesColor,
  getPanelPalette,
  panelCardStyle,
  type DensitySpec,
} from "./panelTheme";

type ChartPeriod = "24h" | "7d" | "30d";

const PERIODS: readonly { id: ChartPeriod; range: LedgerRange; bucket: number }[] = [
  { id: "24h", range: "today", bucket: 60 },
  { id: "7d", range: "last7d", bucket: 1440 },
  { id: "30d", range: "last30d", bucket: 1440 },
];

interface BarPoint {
  key: string;
  label: string;
  tokens: number;
  byAgent?: Record<string, number>;
}

/**
 * Compact Agent HUD 0.7.1 token histogram card with `24h` / `7d` / `30d` switcher,
 * stacked agent colors, and hover detail tooltip.
 */
export function TokenChartSection({
  snapshot,
  focusAgent,
  light,
  density = DENSITY_METRICS.normal,
  preview = false,
  onStats,
}: {
  snapshot: HudSnapshot;
  focusAgent?: AgentKind | null;
  light: boolean;
  density?: DensitySpec;
  preview?: boolean;
  onStats?: () => void;
}) {
  const { t } = useI18n();
  const colors = getPanelPalette(light);
  const [period, setPeriod] = useState<ChartPeriod>("24h");
  const [stats, setStats] = useState<StatisticsResponse | null>(null);
  const [hovered, setHovered] = useState<number | null>(null);

  useEffect(() => {
    if (preview) return;
    let alive = true;
    const spec = PERIODS.find((p) => p.id === period) ?? PERIODS[0];
    void api
      .ledgerStatistics({
        range: spec.range,
        bucket_minutes: spec.bucket,
        agent: focusAgent ?? null,
      })
      .then((res) => {
        if (alive) setStats(res);
      })
      .catch(() => {
        if (alive) setStats(null);
      });
    return () => {
      alive = false;
    };
  }, [period, focusAgent, preview, snapshot.usage.today_tokens, snapshot.usage.last_30d_tokens]);

  const points = useMemo<BarPoint[]>(() => {
    if (stats && stats.buckets.length > 0) {
      return stats.buckets.map((b) => {
        const d = new Date(b.bucket_start_ms);
        const label =
          period === "24h"
            ? d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })
            : `${d.getMonth() + 1}/${d.getDate()}`;
        return {
          key: String(b.bucket_start_ms),
          label,
          tokens: b.selected_tokens ?? b.total_tokens,
          byAgent: b.by_agent,
        };
      });
    }
    const sliceCount = period === "24h" ? 7 : period === "7d" ? 7 : 30;
    return (snapshot.usage.daily ?? []).slice(-sliceCount).map((d) => ({
      key: d.date,
      label: d.date.slice(5),
      tokens: d.total_tokens,
    }));
  }, [stats, period, snapshot.usage.daily]);

  const agentKeys = useMemo(() => {
    const keys: string[] = [];
    for (const p of points) {
      if (!p.byAgent) continue;
      for (const k of Object.keys(p.byAgent)) {
        if (!keys.includes(k) && (p.byAgent[k] ?? 0) > 0) keys.push(k);
      }
    }
    return keys;
  }, [points]);

  const totalTokens = useMemo(() => {
    if (stats) return stats.selected_tokens ?? stats.totals.total_tokens;
    if (period === "24h") return snapshot.usage.today_tokens;
    return points.reduce((sum, p) => sum + p.tokens, 0);
  }, [stats, period, snapshot.usage.today_tokens, points]);

  const peak = Math.max(1, ...points.map((p) => p.tokens));
  const hasBars = points.some((p) => p.tokens > 0);
  const hoveredPoint = hovered != null ? points[hovered] : null;

  return (
    <section
      data-hud-section="tokens"
      className="flex flex-col"
      style={{
        ...panelCardStyle(colors, density),
        gap: 6,
      }}
    >
      <div className="flex min-h-[18px] items-center gap-2">
        <button
          type="button"
          onClick={onStats}
          disabled={!onStats}
          className="border-0 bg-transparent p-0 text-[12.5px] font-semibold"
          style={{
            color: colors.text,
            cursor: onStats ? "pointer" : "default",
          }}
        >
          {t("hud.section_token_usage")}
        </button>

        <span className="flex-1" />

        <div className="flex items-center gap-0.5">
          {PERIODS.map((p) => {
            const active = period === p.id;
            return (
              <button
                key={p.id}
                type="button"
                aria-pressed={active}
                onClick={() => setPeriod(p.id)}
                className="cursor-pointer border-0 px-1.5 py-0.5 text-[9.5px] font-semibold transition-colors"
                style={{
                  borderRadius: 5,
                  lineHeight: "12px",
                  background: active ? colors.selected : "transparent",
                  color: active ? colors.text : colors.tertiary,
                }}
              >
                {p.id}
              </button>
            );
          })}
        </div>

        <span
          className="hud-tabular truncate text-[11.5px] whitespace-nowrap"
          style={{ color: colors.secondary }}
        >
          {hoveredPoint
            ? `${hoveredPoint.label} · ${formatCompactTokens(hoveredPoint.tokens)}`
            : `${period} · ${formatCompactTokens(totalTokens)} tok`}
        </span>
      </div>

      <div
        className="relative flex h-10 items-end gap-[2px] px-1 pt-1"
        style={{ boxShadow: `inset 0 -1px 0 ${colors.divider}` }}
        onPointerLeave={() => setHovered(null)}
      >
        {hasBars ? (
          points.map((pt, index) => {
            const heightPct = pt.tokens > 0 ? Math.max(8, (pt.tokens / peak) * 95) : 0;
            const isDim = hovered != null && hovered !== index;
            const segments =
              agentKeys.length > 1 && pt.byAgent
                ? agentKeys
                    .map((key, slot) => ({
                      key,
                      slot,
                      value: pt.byAgent?.[key] ?? 0,
                    }))
                    .filter((s) => s.value > 0)
                : null;

            return (
              <div
                key={pt.key}
                onPointerEnter={() => setHovered(index)}
                title={`${pt.label} · ${formatCompactTokens(pt.tokens)} tok`}
                className="flex h-full min-w-0 flex-1 items-end rounded-t-sm transition-opacity duration-120"
                style={{
                  opacity: isDim ? 0.35 : 1,
                  background: hovered === index ? colors.card : "transparent",
                }}
              >
                {heightPct > 0 && (
                  <div
                    className="flex w-full flex-col-reverse overflow-hidden rounded-t-[2px]"
                    style={{ height: `${heightPct}%` }}
                  >
                    {segments && segments.length > 0 ? (
                      segments.map((seg) => (
                        <span
                          key={seg.key}
                          style={{
                            height: `${(seg.value / Math.max(1, pt.tokens)) * 100}%`,
                            minHeight: 1.5,
                            background: chartSeriesColor(seg.slot, light),
                          }}
                        />
                      ))
                    ) : (
                      <span
                        className="block h-full w-full"
                        style={{ background: chartSeriesColor(0, light) }}
                      />
                    )}
                  </div>
                )}
              </div>
            );
          })
        ) : (
          <div
            className="flex h-full w-full items-center justify-center text-[11px]"
            style={{ color: colors.tertiary }}
          >
            {t("ledger.no_data")}
          </div>
        )}
      </div>
    </section>
  );
}
