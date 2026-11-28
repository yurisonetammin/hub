import { useState } from "react";
import { BarChart3 } from "lucide-react";
import { api } from "../../api";
import { useI18n } from "../../i18n";
import { getAgentMeta } from "../AgentBadge";
import type { LedgerRange, StatisticsResponse, UsageBreakdownItem } from "../../types";
import { SectionHead, TOKEN_PARTS, fmtBucketLabel, fmtTokens, useClockLabel, useResource } from "./common";

const RANGES: LedgerRange[] = ["today", "last7d", "last30d", "last90d", "last1y"];
const RANGE_KEYS: Record<LedgerRange, string> = {
  today: "ledger.range_today",
  last7d: "ledger.range_7d",
  last30d: "ledger.range_30d",
  last90d: "ledger.range_90d",
  last1y: "ledger.range_1y",
};
type BreakTab = "agent" | "model" | "project";
const TABS: BreakTab[] = ["agent", "model", "project"];

export function AnalyticsSection() {
  const { t } = useI18n();
  const [range, setRange] = useState<LedgerRange>("last7d");
  const [tab, setTab] = useState<BreakTab>("agent");
  const [hover, setHover] = useState<number | null>(null);
  const clock = useClockLabel();
  const { data, loading, refresh } = useResource<StatisticsResponse>(
    () => api.ledgerStatistics({ range }),
    [range],
  );

  const buckets = data?.buckets ?? [];
  const totals = data?.totals;
  const maxBucket = Math.max(1, ...buckets.map((b) => b.total_tokens));
  const list: UsageBreakdownItem[] =
    tab === "agent" ? (data?.by_agent ?? []) : tab === "model" ? (data?.by_model ?? []) : (data?.by_project ?? []);
  const maxBreak = Math.max(0.0001, ...list.map((i) => i.cost_usd));
  const slot = 360 / Math.max(1, buckets.length);
  const bw = Math.max(1.5, Math.min(18, slot * 0.72));

  const hint = hover !== null && buckets[hover]
    ? t("ledger.bucket_info", {
        time: fmtBucketLabel(buckets[hover].bucket_start_ms, range),
        tokens: fmtTokens(buckets[hover].total_tokens),
        cost: buckets[hover].cost_usd.toFixed(3),
        calls: buckets[hover].calls,
      })
    : t("ledger.chart_hint");

  return (
    <section className="space-y-2 rounded-xl border border-slate-800 bg-slate-900/75 p-3">
      <SectionHead
        icon={<BarChart3 className="h-3.5 w-3.5 text-sky-300" />}
        title={t("ledger.analytics")}
        hint={hint}
        onRefresh={refresh}
        loading={loading}
      />
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1">
          {RANGES.map((r) => (
            <button
              key={r}
              type="button"
              onClick={() => setRange(r)}
              className={`cursor-pointer rounded-md px-2 py-0.5 text-[10.5px] ${
                range === r
                  ? "bg-sky-500/20 text-sky-200 ring-1 ring-sky-400/35"
                  : "bg-slate-800 text-slate-400 hover:text-slate-200"
              }`}
            >
              {t(RANGE_KEYS[r])}
            </button>
          ))}
        </div>
        {clock && (
          <span className="shrink-0 text-[9.5px] tabular-nums text-slate-600">
            {t("ledger.updated_at", { time: clock })}
          </span>
        )}
      </div>

      <div className="grid grid-cols-5 gap-1.5">
        <StatCell label={t("ledger.total_tokens")} value={totals ? fmtTokens(totals.total_tokens) : "-"} cls="text-sky-300" />
        <StatCell label={t("ledger.total_cost")} value={totals ? `$${totals.cost_usd.toFixed(2)}` : "-"} cls="text-emerald-300" />
        <StatCell label={t("ledger.calls")} value={totals ? `${totals.calls}` : "-"} cls="text-slate-100" />
        <StatCell
          label={t("ledger.cache_hit")}
          value={totals ? `${(totals.cache_hit_rate * 100).toFixed(1)}%` : "-"}
          cls="text-amber-300"
        />
        <StatCell
          label={t("ledger.peak_ctx")}
          value={data ? fmtTokens(data.context_used_max) : "-"}
          cls="text-violet-300"
        />
      </div>

      {buckets.length === 0 ? (
        <div className="py-6 text-center text-[11px] text-slate-500">{t("ledger.no_data")}</div>
      ) : (
        <svg
          viewBox="0 0 360 104"
          className="h-[104px] w-full overflow-visible"
          onMouseLeave={() => setHover(null)}
        >
          {buckets.map((b, i) => {
            const x = i * slot + (slot - bw) / 2;
            const scale = (96 / maxBucket) * 0.96;
            let y = 100;
            const isHovered = hover === i;
            const segs = TOKEN_PARTS.map(([key, color]) => {
              const sh = Math.max(0, b.tokens[key]) * scale;
              y -= sh;
              return { key, color, y, sh };
            });
            return (
              <g key={b.bucket_start_ms}>
                {b.total_tokens === 0 ? (
                  <rect x={x} y={98} width={bw} height={2} rx={1} fill="#1e293b" opacity={0.65} />
                ) : (
                  segs
                    .filter((s) => s.sh > 0)
                    .map((s) => (
                      <rect
                        key={s.key}
                        x={x}
                        y={s.y}
                        width={bw}
                        height={Math.max(0.5, s.sh)}
                        fill={s.color}
                        opacity={isHovered ? 1 : 0.85}
                      />
                    ))
                )}
                <rect
                  x={i * slot}
                  y={0}
                  width={slot}
                  height={100}
                  fill="transparent"
                  onMouseEnter={() => setHover(i)}
                />
              </g>
            );
          })}
        </svg>
      )}

      <div className="flex flex-wrap gap-x-2.5 gap-y-1">
        {TOKEN_PARTS.map(([key, color]) => (
          <span key={key} className="flex items-center gap-1 text-[9.5px] text-slate-400">
            <span className="h-1.5 w-1.5 rounded-full" style={{ background: color }} />
            {t(`ledger.tok_${key}`)}
          </span>
        ))}
      </div>

      <div className="space-y-1 pt-0.5">
        <div className="flex items-center justify-between">
          <span className="text-[10px] font-medium text-slate-500">{t("ledger.breakdown")}</span>
          <div className="flex items-center gap-1">
            {TABS.map((k) => (
              <button
                key={k}
                type="button"
                onClick={() => setTab(k)}
                className={`cursor-pointer rounded-md px-1.5 py-0.5 text-[9.5px] ${
                  tab === k
                    ? "bg-sky-500/20 text-sky-200 ring-1 ring-sky-400/35"
                    : "bg-slate-800 text-slate-400 hover:text-slate-200"
                }`}
              >
                {t(`ledger.by_${k}`)}
              </button>
            ))}
          </div>
        </div>
        {list.slice(0, 6).map((item) => (
          <div key={item.key} className="space-y-0.5 text-[10.5px]">
            <div className="flex items-center justify-between gap-2">
              <span className="truncate font-medium text-slate-200">
                {tab === "agent" ? getAgentMeta(item.key).label : item.key}
              </span>
              <span className="shrink-0 tabular-nums text-slate-300">
                {fmtTokens(item.total_tokens)} · ${item.cost_usd.toFixed(3)}
              </span>
            </div>
            <div className="h-1 w-full overflow-hidden rounded-full bg-slate-800">
              <div
                className="h-full rounded-full bg-sky-400/80"
                style={{ width: `${Math.max(6, (item.cost_usd / maxBreak) * 100)}%` }}
              />
            </div>
          </div>
        ))}
        {list.length === 0 && (
          <div className="py-1.5 text-center text-[10px] text-slate-500">{t("ledger.no_data")}</div>
        )}
      </div>
    </section>
  );
}

function StatCell({ label, value, cls }: { label: string; value: string; cls: string }) {
  return (
    <div className="rounded-lg border border-slate-800 bg-slate-950/60 px-1.5 py-1">
      <div className="truncate text-[9px] text-slate-500">{label}</div>
      <div className={`truncate text-[11px] font-semibold tabular-nums ${cls}`}>{value}</div>
    </div>
  );
}
