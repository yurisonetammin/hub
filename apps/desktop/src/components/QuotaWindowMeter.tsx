import { useI18n } from "../i18n";
import { formatQuantity, formatQuotaDuration, quotaUsedPct } from "../quota";
import type { QuotaWindow, WindowOutlook } from "../types";

interface Props {
  window: QuotaWindow;
  outlook?: WindowOutlook;
  showRemaining: boolean;
  now: number;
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

