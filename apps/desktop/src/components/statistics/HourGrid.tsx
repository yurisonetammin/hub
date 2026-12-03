import { useMemo, useState } from "react";
import { useI18n } from "../../i18n";
import type { HeatmapResponse } from "../../types";
import { compactTokens, heatColor, pickLang } from "./statsHelpers";

export interface HourGridProps {
  heatmap: HeatmapResponse | null;
  light: boolean;
}

const HOUR_TICKS = new Set([0, 6, 12, 18, 23]);

export function HourGrid({ heatmap, light }: HourGridProps) {
  const { t, resolvedLang } = useI18n();
  const [hovered, setHovered] = useState<{ day: number; hour: number; tokens: number } | null>(
    null,
  );

  const weekdays = [
    t("ledger.wd_1"),
    t("ledger.wd_2"),
    t("ledger.wd_3"),
    t("ledger.wd_4"),
    t("ledger.wd_5"),
    t("ledger.wd_6"),
    t("ledger.wd_7"),
  ];

  const weekly = heatmap?.weekly ?? [];
  const peak = heatmap?.weekly_peak ?? 0;

  const stats = useMemo(() => {
    let total = 0;
    let work = 0;
    let night = 0;
    let maxCell = { day: -1, hour: -1, tokens: 0 };
    const byDay = Array.from({ length: 7 }, (_, d) => {
      let sum = 0;
      for (let h = 0; h < 24; h++) {
        const val = weekly[d]?.[h] ?? 0;
        sum += val;
        total += val;
        if (d < 5 && h >= 9 && h < 18) work += val;
        if (h < 6) night += val;
        if (val > maxCell.tokens) maxCell = { day: d, hour: h, tokens: val };
      }
      return sum;
    });
    const peakDayIdx = byDay.indexOf(Math.max(...byDay));
    return { total, work, night, maxCell, byDay, peakDayIdx };
  }, [weekly]);

  const levelFor = (tokens: number): number => {
    if (tokens <= 0 || peak <= 0) return 0;
    const ratio = tokens / peak;
    if (ratio > 0.75) return 4;
    if (ratio > 0.5) return 3;
    if (ratio > 0.25) return 2;
    return 1;
  };

  const pct = (part: number) =>
    stats.total > 0 ? `${Math.round((part / stats.total) * 100)}%` : "—";
  const fmtH = (h: number) => `${String(h).padStart(2, "0")}:00`;

  if (!heatmap) {
    return (
      <div
        className="h-[190px] w-full rounded-lg animate-pulse"
        style={{ background: "var(--hud-meter-track)" }}
      />
    );
  }

  return (
    <div className="grid gap-3 min-w-0">
      <div className="relative">
        <div
          className="grid items-center gap-x-[3px] gap-y-1 text-[10px]"
          style={{
            gridTemplateColumns: "26px repeat(24, minmax(0, 1fr))",
            color: "var(--hud-text-muted)",
          }}
          onMouseLeave={() => setHovered(null)}
        >
          <span />
          {Array.from({ length: 24 }, (_, h) => (
            <span key={`hdr-${h}`} className="h-3 hud-tabular">
              {HOUR_TICKS.has(h) ? h : ""}
            </span>
          ))}

          {weekdays.map((wd, dayIdx) => (
            <div key={`row-${dayIdx}`} className="contents">
              <span className="pr-1">{wd}</span>
              {Array.from({ length: 24 }, (_, hour) => {
                const val = weekly[dayIdx]?.[hour] ?? 0;
                const isHover = hovered?.day === dayIdx && hovered?.hour === hour;
                return (
                  <div
                    key={`${dayIdx}-${hour}`}
                    onMouseEnter={() => setHovered({ day: dayIdx, hour, tokens: val })}
                    className="h-5 rounded-[3px] transition-opacity"
                    style={{
                      background: heatColor(levelFor(val), light),
                      outline: isHover ? "1.5px solid var(--hud-text)" : "none",
                      outlineOffset: 1,
                    }}
                  />
                );
              })}
            </div>
          ))}
        </div>

        {/* Footer: Hover readout + Legend */}
        <div
          className="mt-2 flex items-center justify-between gap-2 text-[10.5px]"
          style={{ color: "var(--hud-text-muted)" }}
        >
          <span className="truncate hud-tabular">
            {hovered
              ? `${weekdays[hovered.day]} ${fmtH(hovered.hour)}–${fmtH(hovered.hour + 1)} · ${compactTokens(hovered.tokens)} tokens (${pct(hovered.tokens)})`
              : pickLang(
                  resolvedLang,
                  "悬停任意时段查看 Token 消耗",
                  "Hover any cell to inspect token activity",
                  "セルにカーソルを合わせて詳細を表示",
                )}
          </span>
          <span className="flex shrink-0 items-center gap-1">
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
          </span>
        </div>
      </div>

      {/* Bottom 4-column hour rhythm facts */}
      <div
        className="grid grid-cols-2 gap-3 border-t pt-3 sm:grid-cols-4"
        style={{ borderColor: "var(--hud-border-subtle)" }}
      >
        <div className="grid gap-0.5 min-w-0">
          <span className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
            {pickLang(resolvedLang, "最活跃时段", "Busiest hour", "最活発な時間帯")}
          </span>
          <span className="text-[15px] font-semibold hud-tabular">
            {stats.maxCell.day >= 0
              ? `${weekdays[stats.maxCell.day]} ${fmtH(stats.maxCell.hour)}`
              : "—"}
          </span>
          {stats.maxCell.day >= 0 && (
            <span className="text-[11px] hud-tabular" style={{ color: "var(--hud-text-muted)" }}>
              {compactTokens(stats.maxCell.tokens)} Token
            </span>
          )}
        </div>

        <div className="grid gap-0.5 min-w-0">
          <span className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
            {pickLang(resolvedLang, "最活跃星期", "Busiest weekday", "最活発な曜日")}
          </span>
          <span className="text-[15px] font-semibold">
            {stats.total > 0 ? weekdays[stats.peakDayIdx] : "—"}
          </span>
          {stats.total > 0 && (
            <span className="text-[11px] hud-tabular" style={{ color: "var(--hud-text-muted)" }}>
              {pct(stats.byDay[stats.peakDayIdx])}
            </span>
          )}
        </div>

        <div className="grid gap-0.5 min-w-0">
          <span className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
            {pickLang(resolvedLang, "工作时段", "Working hours", "勤務時間帯")}
          </span>
          <span className="text-[15px] font-semibold hud-tabular">{pct(stats.work)}</span>
          <span className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
            {pickLang(resolvedLang, "工作日 9:00–18:00", "Weekdays 9:00–18:00", "平日 9:00–18:00")}
          </span>
        </div>

        <div className="grid gap-0.5 min-w-0">
          <span className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
            {pickLang(resolvedLang, "深夜时段", "Late at night", "深夜帯")}
          </span>
          <span className="text-[15px] font-semibold hud-tabular">{pct(stats.night)}</span>
          <span className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
            0:00–6:00
          </span>
        </div>
      </div>
    </div>
  );
}
