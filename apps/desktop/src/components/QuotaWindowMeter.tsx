import { useI18n } from "../i18n";
import { formatQuantity, formatQuotaDuration, quotaUsedPct } from "../quota";
import type { QuotaWindow, WindowOutlook } from "../types";

interface Props {
  window: QuotaWindow;
  outlook?: WindowOutlook;
  showRemaining: boolean;
  now: number;
}

type HistoryPoint = NonNullable<WindowOutlook["history"]>[number];

const SPARK_W = 100;
const SPARK_H = 28;
const SPARK_PAD_X = 3;

/** Geometry for the used_pct sparkline: fixed 0-100% domain, oldest -> newest. */
function sparkGeometry(history: HistoryPoint[]) {
  const pts = history.slice(-200);
  const n = pts.length;
  if (n < 2) return null;
  const x = (i: number) => SPARK_PAD_X + (i / (n - 1)) * (SPARK_W - 2 * SPARK_PAD_X);
  const y = (pct: number) =>
    SPARK_H - (Math.min(100, Math.max(0, pct)) / 100) * SPARK_H;
  const line = pts
    .map((p, i) => `${i === 0 ? "M" : "L"}${x(i).toFixed(2)} ${y(p.used_pct).toFixed(2)}`)
    .join(" ");
  const area = `${line} L ${x(n - 1).toFixed(2)} ${SPARK_H} L ${x(0).toFixed(2)} ${SPARK_H} Z`;
  const last = pts[n - 1];
  return { line, area, lastX: x(n - 1), lastY: y(last.used_pct) };
}

/** Quiet inline-SVG line of used_pct history (sky-400 stroke, subtle fill). */
function QuotaHistorySpark({ history }: { history: HistoryPoint[] }) {
  const { t } = useI18n();
  const geo = sparkGeometry(history);
  if (!geo) return null;
  return (
    <div
      role="img"
      aria-label={t("ledger.quota_history")}
      title={t("ledger.quota_history")}
      className="relative h-7 w-full rounded-sm bg-slate-950/40"
    >
      <svg
        viewBox={`0 0 ${SPARK_W} ${SPARK_H}`}
        preserveAspectRatio="none"
        className="h-full w-full"
        aria-hidden="true"
      >
        <path d={geo.area} fill="#38bdf8" opacity={0.12} />
        <path
          d={geo.line}
          fill="none"
          stroke="#38bdf8"
          strokeWidth={1.5}
          strokeLinejoin="round"
          strokeLinecap="round"
          vectorEffect="non-scaling-stroke"
        />
      </svg>
      <span
        className="absolute h-1.5 w-1.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-sky-300 ring-1 ring-sky-400/60"
        style={{ left: `${(geo.lastX / SPARK_W) * 100}%`, top: `${(geo.lastY / SPARK_H) * 100}%` }}
      />
    </div>
  );
}

export function QuotaWindowMeter({ window, outlook, showRemaining, now }: Props) {
  const { t } = useI18n();
  const usedPct = quotaUsedPct(window);
  const pct = usedPct == null ? null : showRemaining ? 100 - usedPct : usedPct;
  const quotaLabel = pct == null ? null : t(showRemaining ? "quota.left_pct" : "quota.used_pct", {
    pct: Math.round(pct),
  });
  const reset = window.resets_at_ms == null ? null : formatQuotaDuration(window.resets_at_ms - now);
  const expired = window.resets_at_ms != null && reset == null;
  const exhausted = expired || outlook?.exhaustion_at_ms == null ? null :
    formatQuotaDuration(outlook.exhaustion_at_ms - now);
  const amount = window.used == null || window.limit == null ? null :
    showRemaining ? Math.max(0, window.limit - window.used) : window.used;
  let bar = "bg-emerald-400";
  if (expired) bar = "bg-slate-600";
  else if (usedPct != null && usedPct >= 90) bar = "bg-rose-500";
  else if (usedPct != null && usedPct >= 70) bar = "bg-amber-400";

  return (
    <div className="space-y-0.5 text-[10.5px]">
      <div className="flex items-baseline justify-between gap-2">
        <span className="truncate text-slate-300">{window.label}</span>
        <span className="text-slate-200 tabular-nums shrink-0">{quotaLabel}</span>
      </div>
      {pct != null && (
        <div
          role="meter"
          aria-label={window.label}
          aria-valuenow={Math.round(pct)}
          aria-valuetext={quotaLabel ?? undefined}
          className="h-1.5 overflow-hidden rounded-full bg-slate-800"
        >
          <div className={`h-full rounded-full transition-all duration-300 ${bar}`} style={{ width: `${pct}%` }} />
        </div>
      )}
      {outlook?.history != null && outlook.history.length >= 2 && (
        <QuotaHistorySpark history={outlook.history} />
      )}
      <div className="flex flex-wrap justify-between gap-x-1 text-[9.5px] tabular-nums text-slate-400">
        {amount != null && window.limit != null && (
          <span>{formatQuantity(amount)} / {formatQuantity(window.limit)} {window.unit}</span>
        )}
        {reset && <span>{t("quota.resets_in", { time: reset })}</span>}
        {expired && <span>{t("quota.window_expired")}</span>}
        {!expired && outlook?.burn_pct_per_hour != null && (
          <span>
            {t(outlook.cycle_estimate ? "quota.burn_cycle" : "quota.burn_sampled", {
              rate: formatQuantity(outlook.burn_pct_per_hour),
            })}
          </span>
        )}
        {exhausted && (
          <span className="text-amber-300">{t("quota.exhaustion", { time: exhausted })}</span>
        )}
        {outlook?.early_reset_at_ms != null && (
          <span className="text-sky-300">{t("quota.early_reset")}</span>
        )}
      </div>
    </div>
  );
}

