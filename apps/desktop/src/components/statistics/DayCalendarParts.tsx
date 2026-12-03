import { getAgentMeta } from "../AgentBadge";
import { useI18n } from "../../i18n";
import type { ActivityStreak } from "../../types";
import {
  agentColor,
  compactTokens,
  fmtLocalizedDate,
  fmtMoney,
  pickLang,
} from "./statsHelpers";

export interface DayCell {
  key: string;
  startMs: number;
  tokens: number;
  costUsd: number;
  byAgent: Record<string, number>;
  outside: boolean;
}

export function DayCalendarTooltip({
  cell,
  left,
  top,
}: {
  cell: DayCell;
  left: number;
  top: number;
}) {
  const { t, resolvedLang } = useI18n();
  const entries = Object.entries(cell.byAgent)
    .sort((a, b) => b[1] - a[1])
    .slice(0, 4);

  return (
    <div
      className="pointer-events-none absolute z-30 w-56 rounded-lg border p-2.5 shadow-xl"
      style={{
        left,
        top,
        backgroundColor: "var(--hud-popover)",
        borderColor: "var(--hud-border)",
        color: "var(--hud-text)",
      }}
    >
      <div className="text-[10.5px]" style={{ color: "var(--hud-text-muted)" }}>
        {fmtLocalizedDate(cell.key, resolvedLang, {
          withYear: true,
          withWeekday: true,
        })}
      </div>
      <div className="mt-0.5 flex items-baseline justify-between gap-2 hud-tabular">
        <strong className="text-[13.5px] font-semibold">
          {cell.tokens > 0 ? `${compactTokens(cell.tokens)} tokens` : t("ledger.no_data")}
        </strong>
        {cell.costUsd > 0 && (
          <span className="text-[11px]" style={{ color: "var(--hud-text-secondary)" }}>
            {fmtMoney(cell.costUsd, "USD")}
          </span>
        )}
      </div>
      {entries.length > 0 && (
        <div
          className="mt-1.5 space-y-1 border-t pt-1.5 text-[11px]"
          style={{ borderColor: "var(--hud-border-subtle)" }}
        >
          {entries.map(([ag, tok]) => (
            <div key={ag} className="flex items-center justify-between gap-2">
              <span className="flex items-center gap-1.5 truncate">
                <span
                  className="h-2 w-2 shrink-0 rounded-full"
                  style={{ background: agentColor(ag) }}
                />
                <span className="truncate">{getAgentMeta(ag).label}</span>
              </span>
              <span
                className="shrink-0 hud-tabular"
                style={{ color: "var(--hud-text-secondary)" }}
              >
                {compactTokens(tok)}
              </span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

export function StreakSummaryStrip({ streak }: { streak: ActivityStreak | null }) {
  const { t, resolvedLang } = useI18n();

  return (
    <div
      className="grid grid-cols-2 gap-3 border-t pt-3 sm:grid-cols-4"
      style={{ borderColor: "var(--hud-border-subtle)" }}
    >
      <StreakFact
        label={t("stats.activity_active_days")}
        value={streak ? `${streak.active_days} / ${streak.span_days}` : "—"}
        caption={pickLang(
          resolvedLang,
          "有 Token 记录的天数",
          "Days with any tokens",
          "記録のある日数",
        )}
      />
      <StreakFact
        label={t("stats.activity_daily_avg")}
        value={
          streak && streak.active_days > 0
            ? compactTokens(streak.avg_active_day_tokens)
            : "—"
        }
        caption={pickLang(resolvedLang, "平均每天 Token", "Tokens on average", "1日平均 Token")}
      />
      <StreakFact
        label={t("stats.activity_peak_day")}
        value={
          streak && streak.peak_day_tokens > 0
            ? compactTokens(streak.peak_day_tokens)
            : "—"
        }
        caption={
          streak?.peak_day_date
            ? fmtLocalizedDate(streak.peak_day_date, resolvedLang, { withWeekday: true })
            : undefined
        }
      />
      <StreakFact
        label={t("stats.activity_streak")}
        value={
          streak
            ? pickLang(
                resolvedLang,
                `${streak.current_streak_days} 天`,
                `${streak.current_streak_days} days`,
                `${streak.current_streak_days} 日`,
              )
            : "—"
        }
        caption={
          streak
            ? t("stats.activity_longest_streak", { days: streak.longest_streak_days })
            : undefined
        }
      />
    </div>
  );
}

function StreakFact({
  label,
  value,
  caption,
}: {
  label: string;
  value: string;
  caption?: string;
}) {
  return (
    <div className="grid gap-0.5 min-w-0">
      <span className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
        {label}
      </span>
      <span className="text-[15px] font-semibold hud-tabular">{value}</span>
      {caption && (
        <span className="truncate text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
          {caption}
        </span>
      )}
    </div>
  );
}
