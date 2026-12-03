import { useEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../../i18n";
import type { StatisticsBucket, StatisticsResponse } from "../../types";
import { DayCalendarTooltip, StreakSummaryStrip, type DayCell } from "./DayCalendarParts";
import {
  fmtLocalizedDate,
  heatColor,
  localDateKey,
  localeTag,
  parseLocalDate,
  pickLang,
} from "./statsHelpers";

export interface DayCalendarProps {
  yearData: StatisticsResponse | null;
  selectedDay: string | null;
  onSelectDay: (day: string) => void;
  focus: { fromMs: number; toMs: number } | null;
  light: boolean;
}

function startOfLocalDay(d: Date): Date {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate(), 0, 0, 0, 0);
}

function addLocalDays(d: Date, delta: number): Date {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + delta, 0, 0, 0, 0);
}

function mondayOfWeek(d: Date): Date {
  const diff = (d.getDay() + 6) % 7;
  return addLocalDays(startOfLocalDay(d), -diff);
}

function buildQuartileLevel(values: number[]): (v: number) => number {
  const sorted = values.filter((v) => v > 0).sort((a, b) => a - b);
  if (sorted.length === 0) return () => 0;
  const at = (q: number) =>
    sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))];
  const cuts = [at(0.25), at(0.5), at(0.75)];
  return (v) => (v <= 0 ? 0 : 1 + cuts.filter((c) => v > c).length);
}

export function DayCalendar({
  yearData,
  selectedDay,
  onSelectDay,
  focus,
  light,
}: DayCalendarProps) {
  const { t, resolvedLang } = useI18n();
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [width, setWidth] = useState(820);
  const [hovered, setHovered] = useState<{ cell: DayCell; x: number; y: number } | null>(
    null,
  );

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const update = () => setWidth(el.clientWidth || 820);
    update();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const labelW = 24;
  const gap = 3;
  const weekCount = Math.max(
    16,
    Math.min(53, Math.floor((width - labelW) / (13 + gap)) || 52),
  );

  const { weeks, firstDateStr } = useMemo(() => {
    const map = new Map<string, StatisticsBucket>();
    for (const b of yearData?.buckets ?? []) {
      const key = localDateKey(b.bucket_start_ms);
      const prev = map.get(key);
      if (!prev) {
        map.set(key, b);
      } else {
        const mergedAgents: Record<string, number> = { ...prev.by_agent };
        for (const [ag, v] of Object.entries(b.by_agent)) {
          mergedAgents[ag] = (mergedAgents[ag] ?? 0) + v;
        }
        map.set(key, {
          ...prev,
          selected_tokens: prev.selected_tokens + b.selected_tokens,
          cost_usd: prev.cost_usd + b.cost_usd,
          by_agent: mergedAgents,
        });
      }
    }

    const today = startOfLocalDay(new Date());
    const todayMs = today.getTime();
    const firstMon = addLocalDays(mondayOfWeek(today), -(weekCount - 1) * 7);
    const firstStr = yearData?.streak.first_date ?? null;
    const firstMs = firstStr ? parseLocalDate(firstStr).getTime() : null;

    const grid: DayCell[][] = [];
    for (let w = 0; w < weekCount; w++) {
      const col: DayCell[] = [];
      for (let r = 0; r < 7; r++) {
        const ms = addLocalDays(firstMon, w * 7 + r).getTime();
        const key = localDateKey(ms);
        const bucket = map.get(key);
        col.push({
          key,
          startMs: ms,
          tokens: bucket?.selected_tokens ?? 0,
          costUsd: bucket?.cost_usd ?? 0,
          byAgent: bucket?.by_agent ?? {},
          outside: ms > todayMs || (firstMs != null && ms < firstMs),
        });
      }
      grid.push(col);
    }
    return { weeks: grid, firstDateStr: firstStr };
  }, [yearData, weekCount]);

  const levelOf = useMemo(
    () => buildQuartileLevel(weeks.flat().map((c) => c.tokens)),
    [weeks],
  );

  const cellSize = weeks.length
    ? Math.max(8, Math.min(18, Math.floor((width - labelW) / weeks.length) - gap))
    : 13;
  const step = cellSize + gap;
  const topPad = 16;
  const svgW = labelW + weeks.length * step;
  const svgH = topPad + 7 * step;
  const todayMs = startOfLocalDay(new Date()).getTime();
  const loc = localeTag(resolvedLang);

  const monthLabels = weeks.map((col, idx) => {
    const firstOfMonth = col.find((c) => new Date(c.startMs).getDate() === 1);
    if (firstOfMonth) return new Date(firstOfMonth.startMs);
    if (idx === 0 && col[0]) return new Date(col[0].startMs);
    return null;
  });

  const wdLabels = [t("ledger.wd_1"), "", t("ledger.wd_3"), "", t("ledger.wd_5"), "", ""];

  return (
    <div ref={containerRef} className="relative grid gap-3.5 min-w-0">
      <div className="grid gap-1.5 min-w-0">
        {!yearData ? (
          <div
            className="h-[130px] w-full rounded-lg animate-pulse"
            style={{ background: "var(--hud-meter-track)" }}
          />
        ) : (
          <svg
            width={svgW}
            height={svgH}
            role="img"
            aria-label={t("stats.activity_title")}
            className="block overflow-visible"
            onMouseLeave={() => setHovered(null)}
          >
            {monthLabels.map((m, idx) =>
              m ? (
                <text
                  key={`m-${idx}`}
                  x={labelW + idx * step}
                  y={10}
                  fontSize={10}
                  fill="var(--hud-text-muted)"
                >
                  {m.toLocaleDateString(loc, { month: "short" })}
                </text>
              ) : null,
            )}

            {wdLabels.map((lbl, rowIdx) =>
              lbl ? (
                <text
                  key={`w-${rowIdx}`}
                  x={0}
                  y={topPad + rowIdx * step + cellSize - 1}
                  fontSize={10}
                  fill="var(--hud-text-muted)"
                >
                  {lbl}
                </text>
              ) : null,
            )}

            {weeks.map((col, colIdx) =>
              col.map((cell, rowIdx) => {
                if (cell.startMs > todayMs) return null;
                const x = labelW + colIdx * step;
                const y = topPad + rowIdx * step;
                const isSelected = selectedDay === cell.key;
                const dimmed =
                  focus != null &&
                  (cell.startMs < startOfLocalDay(new Date(focus.fromMs)).getTime() ||
                    cell.startMs > focus.toMs);
                const fill = cell.outside
                  ? light
                    ? "rgba(0,0,0,0.03)"
                    : "rgba(255,255,255,0.025)"
                  : heatColor(levelOf(cell.tokens), light);

                return (
                  <rect
                    key={cell.key}
                    x={x}
                    y={y}
                    width={cellSize}
                    height={cellSize}
                    rx={Math.min(3, cellSize / 4)}
                    fill={fill}
                    opacity={dimmed && !isSelected ? 0.3 : 1}
                    stroke={isSelected ? "var(--hud-text)" : "none"}
                    strokeWidth={isSelected ? 1.5 : 0}
                    style={{ cursor: cell.outside ? "default" : "pointer" }}
                    onMouseEnter={() => setHovered({ cell, x, y })}
                    onClick={() => {
                      if (!cell.outside) onSelectDay(cell.key);
                    }}
                  />
                );
              }),
            )}
          </svg>
        )}

        <div
          className="flex items-center gap-1.5 text-[10.5px]"
          style={{ color: "var(--hud-text-muted)", maxWidth: Math.max(svgW, 240) }}
        >
          <span className="mr-auto truncate">
            {firstDateStr
              ? t("stats.activity_recorded_since", {
                  date: fmtLocalizedDate(firstDateStr, resolvedLang, { withYear: true }),
                })
              : ""}
          </span>
          <span>{pickLang(resolvedLang, "少", "Less", "少")}</span>
          {[0, 1, 2, 3, 4].map((lvl) => (
            <span
              key={lvl}
              aria-hidden="true"
              className="inline-block h-[10px] w-[10px] rounded-[2px]"
              style={{ background: heatColor(lvl, light) }}
            />
          ))}
          <span>{pickLang(resolvedLang, "多", "More", "多")}</span>
        </div>

        {hovered && (
          <DayCalendarTooltip
            cell={hovered.cell}
            left={
              hovered.x + cellSize + 232 > width
                ? Math.max(0, hovered.x - 232)
                : hovered.x + cellSize + 8
            }
            top={Math.max(0, hovered.y - 24)}
          />
        )}
      </div>

      <StreakSummaryStrip streak={yearData?.streak ?? null} />
    </div>
  );
}
