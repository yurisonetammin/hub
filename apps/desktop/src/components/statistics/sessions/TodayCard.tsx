import { useI18n } from "../../../i18n";
import type { SessionUsageRef, SessionView } from "../../../types";
import { AgentIcon } from "../../AgentBadge";
import {
  SESSION_COLORS,
  fmtCompactTok,
  resolveSessionTitle,
} from "./sessionHelpers";

interface Props {
  todayRows: SessionUsageRef[];
  liveById: Map<string, SessionView>;
  selectedKey: string | null;
  onSelect: (ref: SessionUsageRef) => void;
}

export function TodayCard({
  todayRows,
  liveById,
  selectedKey,
  onSelect,
}: Props) {
  const { t } = useI18n();

  const sums = todayRows.reduce(
    (acc, r) => {
      acc.input += r.tokens.input;
      acc.reasoning += r.tokens.reasoning;
      acc.output += r.tokens.output;
      acc.cache_read += r.tokens.cache_read;
      acc.total += r.total_tokens;
      return acc;
    },
    { input: 0, reasoning: 0, output: 0, cache_read: 0, total: 0 },
  );

  const totalToday = Math.max(1, sums.total);
  const topRows = [...todayRows]
    .sort((a, b) => b.total_tokens - a.total_tokens)
    .slice(0, 5);

  const legend = [
    { label: t("stats.tok_input"), color: SESSION_COLORS.input, val: sums.input },
    { label: t("stats.tok_reasoning"), color: SESSION_COLORS.reasoning, val: sums.reasoning },
    { label: t("stats.tok_output"), color: SESSION_COLORS.output, val: sums.output },
    { label: t("sessions.tok_cache_read"), color: SESSION_COLORS.cache_read, val: sums.cache_read },
  ];

  return (
    <div
      className="rounded-xl border p-3 space-y-2.5"
      style={{
        backgroundColor: "var(--hud-card)",
        borderColor: "var(--hud-card-border)",
      }}
    >
      {/* 2x2 Today Token Legend */}
      <div className="grid grid-cols-2 gap-x-4 gap-y-1 text-[11px]">
        {legend.map((item) => (
          <div key={item.label} className="flex items-center justify-between gap-2">
            <span className="flex items-center gap-1.5" style={{ color: "var(--hud-text-muted)" }}>
              <span
                className="h-1.5 w-1.5 rounded-sm shrink-0"
                style={{ backgroundColor: item.color }}
              />
              {item.label}
            </span>
            <span className="hud-tabular font-medium" style={{ color: "var(--hud-text)" }}>
              {fmtCompactTok(item.val)}
            </span>
          </div>
        ))}
      </div>

      {topRows.length > 0 && (
        <div
          className="border-t pt-2 space-y-1.5"
          style={{ borderColor: "var(--hud-border-subtle)" }}
        >
          <div className="flex items-center justify-between text-[11px]">
            <span className="font-semibold" style={{ color: "var(--hud-text)" }}>
              {t("sessions.today_where")}
            </span>
            <span style={{ color: "var(--hud-text-muted)" }}>{t("sessions.share_col")}</span>
          </div>
          {topRows.map((row) => {
            const key = `${row.agent}:${row.session_id}`;
            const pct = Math.round((row.total_tokens / totalToday) * 100);
            const title = resolveSessionTitle(row, liveById.get(key));
            const active = selectedKey === key;
            return (
              <button
                key={key}
                type="button"
                onClick={() => onSelect(row)}
                className="w-full cursor-pointer text-left space-y-1 rounded-md px-1 py-0.5 transition hover:opacity-95"
                style={{
                  backgroundColor: active ? "var(--hud-accent-soft)" : "transparent",
                }}
              >
                <div className="flex items-start justify-between gap-2 text-[11.5px]">
                  <span className="flex min-w-0 flex-1 items-start gap-1.5">
                    <span className="mt-0.5 shrink-0">
                      <AgentIcon agent={row.agent} size={12} />
                    </span>
                    <span
                      className="line-clamp-2 min-w-0 flex-1 break-words font-medium leading-snug"
                      style={{ color: "var(--hud-text)" }}
                      title={title}
                    >
                      {title}
                    </span>
                  </span>
                  <span className="hud-tabular shrink-0 flex items-center gap-1.5 pt-0.5">
                    <span className="font-semibold" style={{ color: "var(--hud-text)" }}>
                      {fmtCompactTok(row.total_tokens)}
                    </span>
                    <span style={{ color: "var(--hud-text-muted)" }}>{pct}%</span>
                  </span>
                </div>
                <div
                  className="h-1 w-full overflow-hidden rounded-full"
                  style={{ backgroundColor: "var(--hud-meter-track)" }}
                >
                  <div
                    className="h-full rounded-full"
                    style={{
                      width: `${Math.max(4, pct)}%`,
                      backgroundColor: "var(--hud-text-secondary)",
                      opacity: 0.72,
                    }}
                  />
                </div>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
