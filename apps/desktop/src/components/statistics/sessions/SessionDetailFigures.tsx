import { useI18n } from "../../../i18n";
import type { SessionUsageDetail, SessionUsageRef } from "../../../types";
import { fmtMoney } from "../statsHelpers";
import { fmtCompactTok, tokensNoCacheRead } from "./sessionHelpers";

interface Props {
  selected: SessionUsageRef;
  detail: SessionUsageDetail | null;
}

export function SessionDetailFigures({ selected, detail }: Props) {
  const { t } = useI18n();
  const totals = detail?.totals;
  const totalTok = totals?.total_tokens ?? selected.total_tokens;
  const noCache = totals
    ? tokensNoCacheRead(totals.tokens)
    : tokensNoCacheRead(selected.tokens);
  const cost = totals?.cost_usd ?? selected.cost_usd;
  const turns = detail?.turns ?? [];
  const turnCount = turns.length > 0 ? turns.length : selected.turn_count || selected.calls;
  const calls = totals?.calls ?? selected.calls;

  const lastTurn = turns.at(-1);
  const ctxUsed = lastTurn?.context_used ?? selected.context_used ?? 0;
  const ctxWin =
    detail?.context_window ||
    lastTurn?.context_window ||
    selected.context_window ||
    0;
  const ctxPct = ctxWin > 0 ? Math.min(100, Math.round((ctxUsed / ctxWin) * 100)) : null;

  const cacheHit = Math.round((totals?.cache_hit_rate ?? selected.cache_hit_rate) * 100);
  const cacheRead = totals?.tokens.cache_read ?? selected.tokens.cache_read;
  const cacheWrite = totals?.tokens.cache_write ?? selected.tokens.cache_write;

  const cards = [
    {
      label: "Token",
      value: fmtCompactTok(totalTok),
      sub: t("sessions.excl_cache", { tokens: fmtCompactTok(noCache) }),
    },
    {
      label: t("sessions.kpi_cost"),
      value: cost > 0.005 ? fmtMoney(cost) : "—",
      sub: "",
    },
    {
      label: t("sessions.kpi_turns"),
      value: String(turnCount),
      sub: t("sessions.calls_count", { count: calls }),
    },
    {
      label: t("sessions.context_label"),
      value: ctxPct != null ? `${ctxPct}%` : fmtCompactTok(ctxUsed),
      sub: ctxWin > 0 ? t("sessions.context_of", { total: fmtCompactTok(ctxWin) }) : "",
    },
    {
      label: t("sessions.kpi_cache_hit"),
      value: `${cacheHit}%`,
      sub: t("sessions.cache_rw", {
        read: fmtCompactTok(cacheRead),
        write: fmtCompactTok(cacheWrite),
      }),
    },
  ];

  return (
    <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-5">
      {cards.map((c) => (
        <div
          key={c.label}
          className="rounded-xl border px-3 py-2.5 text-center"
          style={{
            backgroundColor: "var(--hud-card)",
            borderColor: "var(--hud-card-border)",
          }}
        >
          <div className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
            {c.label}
          </div>
          <div
            className="hud-tabular mt-0.5 text-[20px] font-bold leading-tight"
            style={{ color: "var(--hud-text)" }}
          >
            {c.value}
          </div>
          {c.sub && (
            <div
              className="hud-tabular mt-0.5 truncate text-[10.5px]"
              style={{ color: "var(--hud-text-muted)" }}
              title={c.sub}
            >
              {c.sub}
            </div>
          )}
        </div>
      ))}
    </div>
  );
}
