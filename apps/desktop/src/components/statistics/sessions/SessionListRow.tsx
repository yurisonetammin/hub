import { useState } from "react";
import { useI18n } from "../../../i18n";
import type { SessionUsageRef, SessionView } from "../../../types";
import { AgentIcon, STATUS_META } from "../../AgentBadge";
import { fmtMoney } from "../statsHelpers";
import { SessionRequestPanel } from "./SessionRequestPanel";
import {
  fmtCompactTok,
  fmtRelativeAge,
  resolveSessionPath,
  resolveSessionTitle,
} from "./sessionHelpers";

interface Props {
  row: SessionUsageRef;
  live?: SessionView | null;
  selected: boolean;
  light: boolean;
  now: number;
  onSelect: () => void;
}

export function SessionListRow({
  row,
  live,
  selected,
  light,
  now,
  onSelect,
}: Props) {
  const { t } = useI18n();
  const [requestsOpen, setRequestsOpen] = useState(false);
  const title = resolveSessionTitle(row, live);
  const fullPath = resolveSessionPath(row, live);
  const bars = row.turn_bars && row.turn_bars.length > 0 ? row.turn_bars : [row.total_tokens];
  const peak = Math.max(1, ...bars);
  const peakIdx = bars.indexOf(peak);
  const turns = row.turn_count && row.turn_count > 0 ? row.turn_count : Math.max(1, row.calls);
  const ctxUsed = row.context_used ?? 0;
  const ctxWin = row.context_window ?? 0;
  const ctxPct = ctxWin > 0 ? Math.min(100, Math.round((ctxUsed / ctxWin) * 100)) : 0;
  const statusMeta = live ? STATUS_META[live.status] : null;
  const pendingRequests = live?.pending_approval_count ?? 0;

  return (
    <div
      role="button"
      tabIndex={0}
      onClick={onSelect}
      onKeyDown={(event) => {
        if (event.target !== event.currentTarget) return;
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          onSelect();
        }
      }}
      className="flex w-full cursor-pointer flex-col gap-2 rounded-xl border px-3 py-2.5 text-left transition-all"
      style={{
        backgroundColor: selected
          ? light
            ? "rgba(0, 122, 255, 0.08)"
            : "rgba(255, 255, 255, 0.09)"
          : "var(--hud-card)",
        borderColor: selected
          ? "var(--hud-accent)"
          : "var(--hud-card-border)",
      }}
    >
      {/* Top row: Generous full-width conversation title + token summary */}
      <div className="flex w-full items-start justify-between gap-3">
        <div className="flex min-w-0 flex-1 items-start gap-2">
          <span className="relative mt-0.5 inline-flex shrink-0">
            <AgentIcon agent={row.agent} size={14} light={light} />
            {statusMeta && (
              <span
                className={`absolute -right-0.5 -bottom-0.5 h-1.5 w-1.5 rounded-full ${statusMeta.dotClass}`}
              />
            )}
          </span>
          <span
            className="line-clamp-2 min-w-0 flex-1 break-words text-[12.5px] font-semibold leading-snug"
            style={{ color: "var(--hud-text)" }}
            title={title}
          >
            {title}
          </span>
        </div>

        <div className="flex shrink-0 flex-col items-end text-right">
          <span
            className="hud-tabular text-[13px] font-bold leading-tight"
            style={{ color: "var(--hud-text)" }}
          >
            {fmtCompactTok(row.total_tokens)}
          </span>
          {row.cost_usd > 0.005 && (
            <span
              className="hud-tabular text-[10px]"
              style={{ color: "var(--hud-text-muted)" }}
            >
              ≈ {fmtMoney(row.cost_usd)}
            </span>
          )}
        </div>
      </div>

      {/* Bottom row: Model · project path + compact turn sparkline + context meter */}
      <div className="flex w-full items-end justify-between gap-3">
        <div className="min-w-0 flex-1 space-y-0.5">
          <div
            className="truncate text-[10.5px]"
            style={{ color: "var(--hud-text-muted)" }}
            title={fullPath ? `${row.model} · ${fullPath}` : row.model}
          >
            {row.model}
            {fullPath ? ` · ${fullPath}` : ""}
          </div>
          <div className="hud-tabular text-[10px]" style={{ color: "var(--hud-text-muted)" }}>
            {t("sessions.turns_count", { count: turns })} · {fmtRelativeAge(row.last_at_ms, now, t)}
          </div>
        </div>

        {/* Mini bar sparkline with peak label */}
        <div className="flex h-8 w-[84px] shrink-0 flex-col justify-end sm:w-[96px]">
          <div className="flex h-5 items-end gap-[2px]">
            {bars.map((v, i) => {
              const hPct = Math.max(12, Math.round((v / peak) * 100));
              const isPeak = i === peakIdx && peak > 0;
              return (
                <div
                  key={i}
                  className="relative flex h-full flex-1 flex-col items-center justify-end"
                >
                  {isPeak && (
                    <span
                      className="hud-tabular pointer-events-none absolute -top-3 text-[8.5px] leading-none whitespace-nowrap"
                      style={{ color: "var(--hud-text-secondary)" }}
                    >
                      {fmtCompactTok(peak)}
                    </span>
                  )}
                  <span
                    className="w-full rounded-[1px]"
                    style={{
                      height: `${hPct}%`,
                      backgroundColor: isPeak ? "#f59e0b" : "rgba(229, 229, 231, 0.72)",
                    }}
                  />
                </div>
              );
            })}
          </div>
        </div>

        {/* Context meter */}
        <div className="flex shrink-0 items-center gap-1 text-[10px]">
          <span style={{ color: "var(--hud-text-muted)" }}>
            {t("sessions.context_label")}
          </span>
          {ctxWin > 0 ? (
            <>
              <span
                className="inline-block h-1 w-5 overflow-hidden rounded-full"
                style={{ backgroundColor: "var(--hud-meter-track)" }}
              >
                <span
                  className="block h-full rounded-full"
                  style={{
                    width: `${ctxPct}%`,
                    backgroundColor:
                      ctxPct >= 85 ? "#f59e0b" : "var(--hud-text-secondary)",
                  }}
                />
              </span>
              <span className="hud-tabular" style={{ color: "var(--hud-text-secondary)" }}>
                {ctxPct}%
              </span>
            </>
          ) : (
            <span className="hud-tabular" style={{ color: "var(--hud-text-secondary)" }}>
              {fmtCompactTok(ctxUsed)}
            </span>
          )}
        </div>
      </div>

      {pendingRequests > 0 && (
        <div className="flex items-center">
          <button
            type="button"
            aria-expanded={requestsOpen}
            onClick={(event) => {
              event.stopPropagation();
              setRequestsOpen((open) => !open);
            }}
            className="cursor-pointer rounded-md border px-2 py-0.5 text-[10.5px] font-medium transition hover:opacity-90"
            style={{
              borderColor: "rgba(245, 158, 11, 0.45)",
              backgroundColor: "rgba(245, 158, 11, 0.12)",
              color: "var(--hud-text)",
            }}
          >
            {t("approval.open_requests", { count: pendingRequests })}
          </button>
        </div>
      )}

      {requestsOpen && (
        <div onClick={(event) => event.stopPropagation()}>
          <SessionRequestPanel
            agent={row.agent}
            sessionId={row.session_id}
            onClose={() => setRequestsOpen(false)}
          />
        </div>
      )}
    </div>
  );
}
