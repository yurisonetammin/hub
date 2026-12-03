import { useState } from "react";
import { useI18n } from "../../i18n";
import { quotaUsedPct } from "../../quota";
import type {
  QuotaDisplay,
  QuotaWindow,
  WindowOutlook,
} from "../../types";
import {
  displayQuotaPct,
  levelFillColor,
  levelTextColor,
  quotaLevelFromPct,
} from "../usage-meter";
import { getPanelPalette, type PanelMeasure } from "./panelTheme";
import { computeRowMetric, type RowMetricView } from "./quotaMetrics";

export { computeRowMetric, type RowMetricView };

/**
 * Single quota window row matching Agent HUD 0.7.1:
 * status dot + window label + slim rounded progress bar (+ burn projection) + tabular value + reset countdown.
 */
export function SourceQuotaRow({
  window: w,
  outlook,
  measure,
  quotaDisplay,
  warnPct,
  dangerPct,
  stale,
  now,
  light,
  showReset,
  rowPadding = 4,
  onClick,
}: {
  window: QuotaWindow;
  outlook?: WindowOutlook;
  measure: PanelMeasure;
  quotaDisplay: QuotaDisplay;
  warnPct: number;
  dangerPct: number;
  stale: boolean;
  now: number;
  light: boolean;
  showReset: boolean;
  rowPadding?: number;
  onClick?: () => void;
}) {
  const { t } = useI18n();
  const [hovered, setHovered] = useState(false);
  const colors = getPanelPalette(light);

  const expired = w.resets_at_ms != null && w.resets_at_ms <= now;
  const rawUsed = expired ? 0 : quotaUsedPct(w);
  const shownPct = displayQuotaPct(rawUsed, quotaDisplay);
  const quotaLevel = stale
    ? "stale"
    : quotaLevelFromPct(rawUsed, warnPct, dangerPct);
  const reading = computeRowMetric({
    window: w,
    outlook,
    measure,
    quotaDisplay,
    stale,
    now,
    t,
  });

  const activeLevel =
    measure === "quota"
      ? quotaLevel
      : measure === "burn" && reading.runsOut
        ? "warning"
        : "normal";
  const dotColor = reading.available
    ? levelFillColor(activeLevel, light)
    : colors.tertiary;
  const valueColor = reading.available
    ? levelTextColor(activeLevel, light)
    : colors.secondary;
  const barColor =
    quotaLevel === "stale" ? colors.secondary : levelFillColor(quotaLevel, light);
  const showsBar = measure === "quota" || measure === "burn";
  const solidPct =
    quotaDisplay === "remaining" && reading.projectedPct != null
      ? reading.projectedPct
      : shownPct;

  return (
    <div
      role={onClick ? "button" : undefined}
      tabIndex={onClick ? 0 : undefined}
      title={reading.hint}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onClick={onClick}
      onKeyDown={
        onClick
          ? (e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                onClick();
              }
            }
          : undefined
      }
      className="flex items-center gap-2.5 rounded-md px-1.5 transition-colors duration-120"
      style={{
        paddingTop: rowPadding,
        paddingBottom: rowPadding,
        fontSize: 12,
        lineHeight: "16px",
        cursor: onClick ? "pointer" : "default",
        background: hovered && onClick ? colors.selected : "transparent",
      }}
    >
      <span
        aria-hidden="true"
        className="shrink-0 rounded-full"
        style={{
          width: 7,
          height: 7,
          background: dotColor,
          boxShadow: light || !reading.available ? undefined : `0 0 7px ${dotColor}`,
        }}
      />
      <span
        className="w-[104px] shrink-0 truncate font-medium"
        style={{ color: colors.text }}
        title={w.label}
      >
        {w.label}
      </span>

      {showsBar ? (
        <span
          role="meter"
          aria-label={w.label}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={shownPct != null ? Math.round(shownPct) : undefined}
          className="relative h-1 min-w-0 flex-1 overflow-hidden rounded-full"
          style={{ background: colors.track }}
        >
          {reading.projectedPct != null && shownPct != null && (
            <i
              aria-hidden="true"
              className="absolute top-0 block h-full rounded-full"
              style={{
                left: `${Math.min(shownPct, reading.projectedPct)}%`,
                width: `${Math.abs(reading.projectedPct - shownPct)}%`,
                background: reading.runsOut ? colors.warning : colors.secondary,
                opacity: 0.38,
              }}
            />
          )}
          <i
            aria-hidden="true"
            className="absolute top-0 bottom-0 left-0 block rounded-full transition-all duration-300"
            style={{
              width: `${solidPct ?? 0}%`,
              background: barColor,
            }}
          />
          {measure === "burn" && reading.budgetPct != null && (
            <i
              aria-hidden="true"
              className="absolute top-0 bottom-0 block"
              style={{
                left: `calc(${Math.max(0, Math.min(100, reading.budgetPct))}% - 0.75px)`,
                width: 1.5,
                background: colors.text,
                opacity: 0.65,
              }}
            />
          )}
        </span>
      ) : (
        <span aria-hidden="true" className="min-w-0 flex-1" />
      )}

      <span
        className="hud-tabular min-w-[48px] shrink-0 text-right font-semibold whitespace-nowrap"
        style={{ color: valueColor, fontSize: 12 }}
      >
        {reading.value}
      </span>

      {(showReset || measure !== "quota") && (
        <span
          className="hud-tabular w-[76px] shrink-0 truncate text-right whitespace-nowrap"
          style={{
            fontSize: 11,
            color:
              measure === "burn" && reading.runsOut
                ? colors.warningText
                : colors.secondary,
          }}
          title={reading.detail}
        >
          {reading.detail}
        </span>
      )}
    </div>
  );
}
