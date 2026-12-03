import { formatQuotaDuration } from "../../quota";
import type {
  QuotaDisplay,
  QuotaWindow,
  WindowBudget,
  WindowOutlook,
} from "../../types";
import { displayQuotaPct } from "../usage-meter";

export interface RowMetricView {
  value: string;
  detail: string;
  hint: string;
  available: boolean;
  selectable: boolean;
  runsOut: boolean;
  projectedPct: number | null;
  budgetPct: number | null;
}

export type TranslateFn = (
  key: string,
  vars?: Record<string, string | number>,
) => string;

function formatShortSecs(secs: number): string {
  if (secs < 60) return `${Math.max(1, Math.round(secs))}s`;
  const mins = Math.round(secs / 60);
  if (mins < 60) return `${mins}m`;
  const hours = Math.floor(mins / 60);
  const rem = mins % 60;
  return rem > 0 ? `${hours}h${rem}m` : `${hours}h`;
}

export function formatBudgetHint(budget: WindowBudget, t: TranslateFn): string {
  const expected = Math.round(budget.expected_used_pct);
  const delta = Math.round(Math.abs(budget.pace_delta_pct));
  if (budget.status === "ahead") {
    return t("hover.burn_pace_ahead", { expected, delta });
  }
  if (budget.status === "behind") {
    return t("hover.burn_pace_behind", { expected, delta });
  }
  return t("hover.burn_pace_on_track", { expected });
}

/** Computes burn-rate reading, translucent projection, and linear pace benchmark for one window. */
export function computeBurnMetric(params: {
  window: QuotaWindow;
  outlook?: WindowOutlook;
  rawUsed: number | null;
  quotaDisplay: QuotaDisplay;
  resetText: string;
  now: number;
  t: TranslateFn;
}): RowMetricView {
  const { window: w, outlook, rawUsed, quotaDisplay, resetText, now, t } = params;
  const rate =
    outlook?.burn_pct_per_hour != null && Number.isFinite(outlook.burn_pct_per_hour)
      ? outlook.burn_pct_per_hour
      : null;
  const sampling = outlook?.sampling ?? null;
  const budget = outlook?.budget ?? null;
  const budgetPct =
    budget != null && Number.isFinite(budget.expected_used_pct)
      ? displayQuotaPct(budget.expected_used_pct, quotaDisplay)
      : null;

  if (rate == null) {
    if (sampling) {
      const label = t(
        sampling.after_reset ? "hover.sampling_after_reset" : "hover.sampling",
      );
      const hint = t("hover.sampling_hint", {
        elapsed: formatShortSecs(sampling.elapsed_secs),
        required: formatShortSecs(sampling.required_secs),
      });
      return {
        value: "—",
        detail: label,
        hint,
        available: false,
        selectable: true,
        runsOut: false,
        projectedPct: null,
        budgetPct,
      };
    }
    return {
      value: "—",
      detail: "—",
      hint: t("hover.metric_no_burn_data"),
      available: false,
      selectable: false,
      runsOut: false,
      projectedPct: null,
      budgetPct,
    };
  }

  const prefix = outlook?.cycle_estimate ? "~" : "";
  const value = `${prefix}${rate.toFixed(1)}%/h`;
  const exMs = outlook?.exhaustion_at_ms ?? null;
  const alreadyExhausted = rawUsed != null && rawUsed >= 99.5;
  const runsOut =
    Boolean(outlook?.runs_out_before_reset) ||
    alreadyExhausted ||
    (exMs != null && w.resets_at_ms != null && exMs > now && exMs < w.resets_at_ms);

  let projectedUsed: number | null =
    outlook?.projected_pct != null && Number.isFinite(outlook.projected_pct)
      ? Math.max(0, Math.min(100, outlook.projected_pct))
      : null;
  if (
    projectedUsed == null &&
    rawUsed != null &&
    w.resets_at_ms != null &&
    w.resets_at_ms > now
  ) {
    const hoursLeft = (w.resets_at_ms - now) / 3_600_000;
    projectedUsed = Math.max(0, Math.min(100, rawUsed + rate * hoursLeft));
  }
  const effectiveProjectedUsed = runsOut ? 100 : projectedUsed;
  const showProjection =
    effectiveProjectedUsed != null &&
    rawUsed != null &&
    effectiveProjectedUsed > rawUsed + 0.5;
  const projectedPct = showProjection
    ? displayQuotaPct(effectiveProjectedUsed, quotaDisplay)
    : null;

  let detail = resetText;
  if (alreadyExhausted) {
    detail = t("hover.burn_exhausted");
  } else if (runsOut && exMs != null && exMs > now) {
    detail = t("quota.exhaustion", {
      time: formatQuotaDuration(exMs - now) ?? "<1m",
    });
  } else if (projectedUsed != null) {
    const shownProj = displayQuotaPct(projectedUsed, quotaDisplay) ?? projectedUsed;
    detail = t("hover.burn_end_projected", { pct: Math.round(shownProj) });
  }

  const baseHint = outlook?.cycle_estimate
    ? t("quota.burn_cycle", { rate: rate.toFixed(1) })
    : t("quota.burn_sampled", { rate: rate.toFixed(1) });
  const hintParts = [baseHint, detail !== "—" ? detail : null];
  if (budget) hintParts.push(formatBudgetHint(budget, t));

  return {
    value,
    detail,
    hint: hintParts.filter(Boolean).join(" · "),
    available: true,
    selectable: true,
    runsOut,
    projectedPct,
    budgetPct,
  };
}
