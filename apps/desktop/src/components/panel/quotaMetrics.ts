import { quotaUsedPct } from "../../quota";
import type {
  AccountDetail,
  AccountQuotaView,
  QuotaDisplay,
  QuotaWindow,
  WindowOutlook,
} from "../../types";
import { displayQuotaPct, formatCompactTokens } from "../usage-meter";
import {
  PANEL_MEASURES,
  formatResetCountdown,
  type PanelMeasure,
} from "./panelTheme";
import type { MetricAvailability } from "./MetricPicker";
import {
  computeBurnMetric,
  formatBudgetHint,
  type RowMetricView,
  type TranslateFn,
} from "./quotaBurnMetric";

export type { RowMetricView };

function formatObservedSince(ms: number): string {
  return new Intl.DateTimeFormat(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).format(new Date(ms));
}

/** Computes displayed value, detail, tooltip, burn projection, and pace benchmark for one quota row. */
export function computeRowMetric(params: {
  window: QuotaWindow;
  outlook?: WindowOutlook;
  measure: PanelMeasure;
  quotaDisplay: QuotaDisplay;
  stale: boolean;
  now: number;
  t: TranslateFn;
}): RowMetricView {
  const { window: w, outlook, measure, quotaDisplay, stale, now, t } = params;
  const expired = w.resets_at_ms != null && w.resets_at_ms <= now;
  const rawUsed = expired ? 0 : quotaUsedPct(w);
  const shownPct = displayQuotaPct(rawUsed, quotaDisplay);
  const resetText = formatResetCountdown(w.resets_at_ms, now, t("quota.window_expired"));

  if (measure === "quota") {
    const value = shownPct != null ? `${Math.round(shownPct)}%` : "--";
    const modeLabel = t(
      quotaDisplay === "remaining" ? "quota.display_left" : "quota.display_used",
    );
    const budgetNote = outlook?.budget ? ` · ${formatBudgetHint(outlook.budget, t)}` : "";
    return {
      value,
      detail: resetText,
      hint: `${w.label} · ${modeLabel} ${value} · ${resetText}${budgetNote}`,
      available: shownPct != null && !stale,
      selectable: true,
      runsOut: false,
      projectedPct: null,
      budgetPct: null,
    };
  }

  if (measure === "cost") {
    return {
      value: "—",
      detail: "—",
      hint: t("hover.metric_cost_deferred"),
      available: false,
      selectable: false,
      runsOut: false,
      projectedPct: null,
      budgetPct: null,
    };
  }

  if (stale || rawUsed == null) {
    return {
      value: "—",
      detail: "—",
      hint: stale ? t("quota.stale") : t("hover.metric_quota"),
      available: false,
      selectable: false,
      runsOut: false,
      projectedPct: null,
      budgetPct: null,
    };
  }

  if (measure === "burn") {
    return computeBurnMetric({
      window: w,
      outlook,
      rawUsed,
      quotaDisplay,
      resetText,
      now,
      t,
    });
  }

  if (measure === "tokens") {
    const rate = outlook?.reply_rate ?? null;
    if (rate && Number.isFinite(rate.tokens_per_second) && rate.calls > 0) {
      const formatted =
        rate.tokens_per_second < 10
          ? rate.tokens_per_second.toFixed(1)
          : String(Math.trunc(rate.tokens_per_second));
      const value = `${rate.lower_bound ? "≥" : ""}${formatted}/s`;
      const detail = t("hover.reply_count", { count: rate.calls });
      const hintKey = rate.lower_bound
        ? "hover.reply_rate_lower_bound_hint"
        : "hover.reply_rate_hint";
      return {
        value,
        detail,
        hint: t(hintKey, {
          tokens: Math.round(rate.tokens_out).toLocaleString(),
          calls: rate.calls,
        }),
        available: true,
        selectable: true,
        runsOut: false,
        projectedPct: null,
        budgetPct: null,
      };
    }
    return {
      value: "—",
      detail: "—",
      hint: t("hover.metric_no_reply_data"),
      available: false,
      selectable: false,
      runsOut: false,
      projectedPct: null,
      budgetPct: null,
    };
  }

  // measure === "consumed"
  const consumed = outlook?.consumed ?? null;
  if (consumed && Number.isFinite(consumed.used) && consumed.used >= 0) {
    const value = formatCompactTokens(consumed.used);
    const detail =
      consumed.capacity != null && consumed.capacity >= 0
        ? `/ ${formatCompactTokens(consumed.capacity)}`
        : consumed.tokens_per_hour != null && consumed.tokens_per_hour > 0
          ? `${formatCompactTokens(Math.round(consumed.tokens_per_hour))}/h`
          : consumed.calls != null && consumed.calls > 0
            ? t("sessions.calls_count", { count: consumed.calls })
            : "—";
    const unit = consumed.unit || "tok";
    const hint =
      consumed.observed_from_ms != null && Number.isFinite(consumed.observed_from_ms)
        ? t("hover.consumed_since_hint", {
            used: Math.round(consumed.used).toLocaleString(),
            unit,
            since: formatObservedSince(consumed.observed_from_ms),
          })
        : t("hover.consumed_hint", {
            used: Math.round(consumed.used).toLocaleString(),
            unit,
          });
    return {
      value,
      detail,
      hint,
      available: true,
      selectable: true,
      runsOut: false,
      projectedPct: null,
      budgetPct: null,
    };
  }

  if (w.used != null && w.limit != null && w.limit > 0) {
    return {
      value: formatCompactTokens(w.used),
      detail: `/ ${formatCompactTokens(w.limit)}`,
      hint: `${w.label} · ${Math.round(w.used).toLocaleString()} / ${Math.round(w.limit).toLocaleString()}${w.unit ? ` ${w.unit}` : ""}`,
      available: true,
      selectable: true,
      runsOut: false,
      projectedPct: null,
      budgetPct: null,
    };
  }

  return {
    value: "—",
    detail: "—",
    hint: t("hover.metric_no_consumed_data"),
    available: false,
    selectable: false,
    runsOut: false,
    projectedPct: null,
    budgetPct: null,
  };
}

/** Evaluates availability and tooltip hints for all 5 provider MetricPicker buttons. */
export function computeProviderAvailability(params: {
  accounts: AccountQuotaView[];
  analyticsByAccount: Record<string, AccountDetail | undefined>;
  quotaDisplay: QuotaDisplay;
  now: number;
  t: TranslateFn;
}): Record<PanelMeasure, MetricAvailability> {
  const { accounts, analyticsByAccount, quotaDisplay, now, t } = params;
  const out = {} as Record<PanelMeasure, MetricAvailability>;
  for (const { key, labelKey } of PANEL_MEASURES) {
    if (key === "quota") {
      out[key] = { selectable: true, hint: t(labelKey) };
      continue;
    }
    if (key === "cost") {
      out[key] = { selectable: false, hint: t("hover.metric_cost_deferred") };
      continue;
    }
    let selectable = false;
    let firstHint: string | null = null;
    let fallbackHint: string | null = null;
    for (const acc of accounts) {
      const detail = analyticsByAccount[acc.id];
      const stale = Boolean(detail?.stale);
      acc.windows.forEach((w, idx) => {
        const r = computeRowMetric({
          window: w,
          outlook: detail?.windows[idx],
          measure: key,
          quotaDisplay,
          stale,
          now,
          t,
        });
        if (r.selectable) {
          selectable = true;
          if (!firstHint) firstHint = r.hint;
        } else if (!fallbackHint) {
          fallbackHint = r.hint;
        }
      });
    }
    out[key] = {
      selectable,
      hint: firstHint ?? fallbackHint ?? t(labelKey),
    };
  }
  return out;
}
