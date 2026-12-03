import { useMemo, useState } from "react";
import { useI18n } from "../../i18n";
import type { LedgerRange, StatisticsBucket, StatisticsResponse } from "../../types";
import { UsageBucketTooltip, UsageInlineFilters } from "./UsageChartParts";
import { agentColor, compactTokens, fmtMoney, localeTag } from "./statsHelpers";

export interface UsageStackedChartProps {
  data: StatisticsResponse | null;
  range: LedgerRange;
  selectedDay: string | null;
  availableAgents: string[];
  selectedAgent: string | null;
  onSelectAgent: (agent: string | null) => void;
  selectedModel: string | null;
  onSelectModel: (model: string | null) => void;
  light: boolean;
}

export function UsageStackedChart({
  data,
  range,
  selectedDay,
  availableAgents,
  selectedAgent,
  onSelectAgent,
  selectedModel,
  onSelectModel,
  light,
}: UsageStackedChartProps) {
  const { t, resolvedLang } = useI18n();
  const [openFilter, setOpenFilter] = useState<"model" | "agent" | null>(null);
  const [hoveredIdx, setHoveredIdx] = useState<number | null>(null);

  const buckets = data?.buckets ?? [];
  const models = useMemo(
    () => [...(data?.models ?? [])].sort((a, b) => b.total_tokens - a.total_tokens),
    [data?.models],
  );

  const agentOrder = useMemo(() => {
    const totals = new Map<string, number>();
    for (const b of buckets) {
      for (const [ag, v] of Object.entries(b.by_agent)) {
        totals.set(ag, (totals.get(ag) ?? 0) + v);
      }
    }
    return [...totals.entries()]
      .sort((a, b) => b[1] - a[1])
      .map(([ag]) => ag);
  }, [buckets]);

  const peak = useMemo(
    () => Math.max(0, ...buckets.map((b) => b.selected_tokens)),
    [buckets],
  );

  const loc = localeTag(resolvedLang);
  const isHourly =
    selectedDay != null || range === "today" || (data?.bucket_minutes ?? 1440) < 1440;

  const fmtTick = (ms: number) =>
    new Date(ms).toLocaleString(loc, {
      month: isHourly ? undefined : "short",
      day: isHourly ? undefined : "numeric",
      hour: isHourly ? "2-digit" : undefined,
      minute: isHourly ? "2-digit" : undefined,
      hour12: false,
    });

  const fmtBucketFull = (b: StatisticsBucket) =>
    new Date(b.bucket_start_ms).toLocaleString(loc, {
      month: "short",
      day: "numeric",
      hour: isHourly ? "2-digit" : undefined,
      minute: isHourly ? "2-digit" : undefined,
      hour12: false,
    });

  const xTicks = useMemo(() => {
    if (!data) return [];
    const span = Math.max(1, data.to_ms - data.from_ms);
    return [0, 1 / 3, 2 / 3, 1].map((p) => fmtTick(data.from_ms + span * p));
  }, [data, isHourly, loc]);

  const hoveredBucket = hoveredIdx != null ? buckets[hoveredIdx] ?? null : null;
  const usdOnly = data?.cost_usd_only ?? 0;
  const cnyOnly = data?.cost_cny_only ?? 0;
  const priceEstimateParts: string[] = [];
  if (usdOnly > 0.0005) priceEstimateParts.push(`≈ ${fmtMoney(usdOnly, "USD")}`);
  if (cnyOnly > 0.0005) priceEstimateParts.push(`≈ ${fmtMoney(cnyOnly, "CNY")}`);
  if (priceEstimateParts.length === 0 && data) priceEstimateParts.push("≈ $0.00");

  const svgW = 640;
  const svgH = 196;
  const slotW = buckets.length > 0 ? svgW / buckets.length : svgW;
  const barGap = Math.min(4, Math.max(1, slotW * 0.22));
  const barW = Math.max(2, slotW - barGap);

  return (
    <section className="hud-settings-card flex flex-col justify-between gap-3 px-4 py-3.5 min-w-0">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <strong className="text-[13.5px] font-semibold">
          {t("stats.kpi_tokens")}
        </strong>
        {data ? (
          <div className="flex flex-wrap items-baseline gap-2 hud-tabular">
            <span className="text-[18px] font-semibold tracking-tight">
              {compactTokens(data.selected_tokens)}
            </span>
            <span className="text-[11.5px]" style={{ color: "var(--hud-text-muted)" }}>
              {priceEstimateParts.join(" · ")}
            </span>
          </div>
        ) : (
          <span
            className="h-5 w-28 rounded animate-pulse"
            style={{ background: "var(--hud-meter-track)" }}
          />
        )}
      </div>

      <UsageInlineFilters
        openFilter={openFilter}
        setOpenFilter={setOpenFilter}
        models={models}
        availableAgents={availableAgents}
        selectedModel={selectedModel}
        onSelectModel={onSelectModel}
        selectedAgent={selectedAgent}
        onSelectAgent={onSelectAgent}
        light={light}
      />

      <div className="relative pt-4">
        <span
          className="pointer-events-none absolute right-0 top-0 text-[10px] hud-tabular"
          style={{ color: "var(--hud-text-muted)" }}
        >
          {peak > 0 ? compactTokens(peak) : ""}
        </span>

        {!data ? (
          <div
            className="h-[196px] w-full rounded-lg animate-pulse"
            style={{ background: "var(--hud-meter-track)" }}
          />
        ) : (
          <div
            className="relative border-b"
            style={{ height: svgH, borderColor: "var(--hud-border-subtle)" }}
            onMouseLeave={() => setHoveredIdx(null)}
          >
            <svg
              viewBox={`0 0 ${svgW} ${svgH}`}
              preserveAspectRatio="none"
              className="block h-full w-full"
            >
              <line
                x1={0}
                y1={svgH / 2}
                x2={svgW}
                y2={svgH / 2}
                stroke="var(--hud-border-subtle)"
                strokeDasharray="3 3"
                strokeWidth={1}
              />

              {buckets.map((bucket, idx) => {
                const x = idx * slotW + barGap / 2;
                const isHovered = hoveredIdx === idx;
                const totalH =
                  peak > 0 ? (bucket.selected_tokens / peak) * (svgH - 4) : 0;
                let curY = svgH;

                const segments = agentOrder
                  .map((ag) => ({ ag, val: bucket.by_agent[ag] ?? 0 }))
                  .filter((s) => s.val > 0);

                return (
                  <g
                    key={bucket.bucket_start_ms}
                    onMouseEnter={() => setHoveredIdx(idx)}
                  >
                    <rect
                      x={idx * slotW}
                      y={0}
                      width={slotW}
                      height={svgH}
                      fill={isHovered ? "var(--hud-text)" : "transparent"}
                      fillOpacity={isHovered ? 0.06 : 0}
                    />
                    {totalH > 0.5 &&
                      segments.map((seg, segIdx) => {
                        const segH = Math.max(
                          1,
                          (seg.val / Math.max(1, bucket.selected_tokens)) * totalH,
                        );
                        curY -= segH;
                        const isTop = segIdx === segments.length - 1;
                        return (
                          <rect
                            key={seg.ag}
                            x={x}
                            y={Math.max(0, curY)}
                            width={barW}
                            height={segH + (isTop ? 0 : 0.4)}
                            rx={isTop ? Math.min(2.5, barW / 3) : 0}
                            fill={agentColor(seg.ag)}
                            opacity={hoveredIdx == null || isHovered ? 0.92 : 0.42}
                          />
                        );
                      })}
                  </g>
                );
              })}
            </svg>

            {peak === 0 && (
              <div
                className="pointer-events-none absolute inset-0 flex items-center justify-center text-[12px]"
                style={{ color: "var(--hud-text-muted)" }}
              >
                {t("ledger.no_data")}
              </div>
            )}

            {hoveredBucket && hoveredIdx != null && (
              <UsageBucketTooltip
                bucket={hoveredBucket}
                label={fmtBucketFull(hoveredBucket)}
                alignRight={hoveredIdx > buckets.length * 0.58}
              />
            )}
          </div>
        )}

        {xTicks.length > 0 && (
          <div
            className="mt-1.5 flex items-center justify-between text-[10px] hud-tabular"
            style={{ color: "var(--hud-text-muted)" }}
          >
            {xTicks.map((lbl, i) => (
              <span key={i} className="truncate">
                {lbl}
              </span>
            ))}
          </div>
        )}
      </div>
    </section>
  );
}
