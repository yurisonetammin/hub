import { useState } from "react";
import { Flame } from "lucide-react";
import { api } from "../../api";
import { useI18n } from "../../i18n";
import type { HeatmapDay, HeatmapResponse } from "../../types";
import { SectionHead, fmtTokens, useResource } from "./common";

const DAY_MS = 86_400_000;
const cellFill = (v: number, peak: number): string => {
  if (v <= 0 || peak <= 0) return "#1e293b";
  const r = Math.min(1, v / peak);
  return `rgba(56,189,248,${(0.15 + 0.85 * r).toFixed(2)})`;
};

export function HeatmapSection() {
  const { t } = useI18n();
  const [hoverW, setHoverW] = useState<[number, number] | null>(null);
  const [hoverY, setHoverY] = useState<HeatmapDay | null>(null);
  const { data, loading, refresh } = useResource<HeatmapResponse>(() => api.ledgerHeatmap(), []);

  const weekly = data?.weekly ?? [];
  const peakW = Math.max(1, data?.weekly_peak ?? 1);
  const days = data?.yearly ?? [];
  const peakY = Math.max(1, data?.yearly_peak ?? 1);

  const hint = hoverW
    ? t("ledger.heatmap_hover", {
        day: t(`ledger.wd_${hoverW[0] + 1}`),
        hour: `${String(hoverW[1]).padStart(2, "0")}:00`,
        tokens: fmtTokens(weekly[hoverW[0]]?.[hoverW[1]] ?? 0),
      })
    : hoverY
      ? t("ledger.year_hover", {
          date: hoverY.date,
          tokens: fmtTokens(hoverY.tokens),
          cost: hoverY.cost_usd.toFixed(2),
        })
      : t("ledger.heatmap_hint");

  // GitHub-style layout: columns are Monday-first weeks, rows are weekdays.
  const firstDow = days.length > 0 ? (new Date(`${days[0].date}T00:00:00`).getDay() + 6) % 7 : 0;
  const firstMs = days.length > 0 ? new Date(`${days[0].date}T00:00:00`).getTime() : 0;
  const cells = days.map((d) => {
    const delta = Math.round((new Date(`${d.date}T00:00:00`).getTime() - firstMs) / DAY_MS);
    const dow = (new Date(`${d.date}T00:00:00`).getDay() + 6) % 7;
    return { ...d, col: Math.floor((firstDow + delta) / 7), row: dow };
  });
  const weeks = cells.length > 0 ? cells[cells.length - 1].col + 1 : 0;
  const yearW = 14 + weeks * 13;

  return (
    <section className="space-y-2 rounded-xl border border-slate-800 bg-slate-900/75 p-3">
      <SectionHead
        icon={<Flame className="h-3.5 w-3.5 text-sky-300" />}
        title={t("ledger.heatmap")}
        hint={hint}
        onRefresh={refresh}
        loading={loading}
      />

      <div className="text-[9.5px] text-slate-500">{t("ledger.weekly")}</div>
      <svg viewBox="0 0 360 88" className="h-[88px] w-full">
        {[0, 1, 2, 3, 4, 5, 6].map((d) => (
          <text key={`l${d}`} x={12} y={d * 11 + 8} textAnchor="end" fontSize={7.5} fill="#64748b">
            {t(`ledger.wd_${d + 1}`)}
          </text>
        ))}
        {weekly.map((row, d) =>
          row.map((v, h) => (
            <rect
              key={`${d}-${h}`}
              x={17 + h * 14.25}
              y={d * 11}
              width={11.5}
              height={9}
              rx={2}
              fill={cellFill(v, peakW)}
              opacity={v > 0 ? 1 : 0.6}
              onMouseEnter={() => setHoverW([d, h])}
              onMouseLeave={() => setHoverW(null)}
            />
          )),
        )}
        {[0, 3, 6, 9, 12, 15, 18, 21].map((h) => (
          <text key={`h${h}`} x={17 + h * 14.25 + 5.75} y={86} textAnchor="middle" fontSize={7} fill="#475569">
            {h}
          </text>
        ))}
      </svg>

      <div className="text-[9.5px] text-slate-500">{t("ledger.yearly")}</div>
      {cells.length === 0 ? (
        <div className="py-2 text-center text-[10px] text-slate-500">{t("ledger.no_data")}</div>
      ) : (
        <div className="overflow-x-auto pb-1">
          <svg viewBox={`0 0 ${yearW} 91`} width={yearW} height={91} className="block">
            {[0, 2, 4, 6].map((d) => (
              <text key={`yl${d}`} x={10} y={d * 13 + 10} textAnchor="end" fontSize={7.5} fill="#64748b">
                {t(`ledger.wd_${d + 1}`)}
              </text>
            ))}
            {cells.map((d) => (
              <rect
                key={d.date}
                x={14 + d.col * 13}
                y={d.row * 13}
                width={11}
                height={11}
                rx={2}
                fill={cellFill(d.tokens, peakY)}
                opacity={d.tokens > 0 ? 1 : 0.6}
                onMouseEnter={() => setHoverY(d)}
                onMouseLeave={() => setHoverY(null)}
              />
            ))}
          </svg>
        </div>
      )}
    </section>
  );
}
