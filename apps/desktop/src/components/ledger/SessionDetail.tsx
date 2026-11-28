import { useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { api } from "../../api";
import { useI18n } from "../../i18n";
import type { AgentKind, SessionUsageDetail, SessionUsageRef, TurnInfo } from "../../types";
import { MiniStackBar, fmtDay, fmtHM, fmtTokens, useResource } from "./common";

const PAGE = 30;

export function SessionDetail({
  agent,
  sessionId,
  refs,
}: {
  agent: AgentKind;
  sessionId: string;
  refs?: SessionUsageRef[];
}) {
  const { t } = useI18n();
  const [visible, setVisible] = useState(PAGE);
  const [openTurn, setOpenTurn] = useState<string | null>(null);
  const [childSel, setChildSel] = useState<string | null>(null);
  const { data, loading } = useResource<SessionUsageDetail | null>(
    () => api.ledgerSessionDetail(agent, sessionId),
    [agent, sessionId],
  );

  // Subagent sessions whose parent is this session; click a chip to inspect it.
  const children = (refs ?? []).filter(
    (r) => r.parent_session_id === sessionId && r.session_id !== sessionId,
  );
  const selected =
    childSel == null
      ? null
      : children.find((c) => `${c.agent}:${c.session_id}` === childSel) ?? null;
  if (selected) {
    return <SessionDetail agent={selected.agent} sessionId={selected.session_id} refs={refs} />;
  }

  if (loading) {
    return <div className="px-2 pb-1 text-[10px] text-slate-500">{t("ledger.loading")}</div>;
  }
  const detail = data;
  const turns = detail?.turns ?? [];
  if (!detail || turns.length === 0) {
    return <div className="px-2 pb-1 text-[10px] text-slate-500">{t("ledger.detail_empty")}</div>;
  }

  const maxTurn = Math.max(1, ...turns.map((tu) => tu.total_tokens));
  const shown = turns.slice(Math.max(0, turns.length - visible));

  return (
    <div className="mb-1 space-y-1 rounded-lg border border-slate-800 bg-slate-950/70 p-2">
      {children.length > 0 && (
        <div className="flex flex-wrap items-center gap-1 text-[9.5px]">
          <span className="shrink-0 text-slate-500">{t("ledger.sub_agent")}</span>
          {children.map((c) => (
            <button
              key={`${c.agent}:${c.session_id}`}
              type="button"
              onClick={() => setChildSel(`${c.agent}:${c.session_id}`)}
              className="cursor-pointer rounded bg-slate-800 px-1.5 py-0.5 text-slate-300 hover:bg-slate-700 hover:text-sky-200"
              title={t("ledger.sub_agent")}
            >
              {c.project} · <span className="tabular-nums">{fmtTokens(c.total_tokens)}</span>
            </button>
          ))}
        </div>
      )}
      <div className="flex items-center justify-between text-[10px]">
        <span className="flex items-center gap-1.5">
          <span className="font-semibold text-slate-300">{t("ledger.turns")}</span>
          <span className="rounded bg-slate-800 px-1 py-px text-[9px] text-slate-400">
            {detail.turns_by === "prompt" ? t("ledger.turns_by_prompt") : t("ledger.turns_by_period")}
          </span>
        </span>
        <span className="tabular-nums text-slate-400">
          {fmtTokens(detail.totals.total_tokens)} · ${detail.totals.cost_usd.toFixed(2)}
        </span>
      </div>

      {shown.map((turn) => (
        <TurnRow
          key={turn.id}
          turn={turn}
          max={maxTurn}
          open={openTurn === turn.id}
          onToggle={() => setOpenTurn(openTurn === turn.id ? null : turn.id)}
        />
      ))}

      {turns.length > shown.length && (
        <button
          type="button"
          onClick={() => setVisible((v) => v + PAGE)}
          className="w-full cursor-pointer rounded-md bg-slate-800/70 py-1 text-center text-[10px] text-slate-300 hover:bg-slate-800"
        >
          {t("ledger.load_more")}
        </button>
      )}
    </div>
  );
}

function TurnRow({
  turn,
  max,
  open,
  onToggle,
}: {
  turn: TurnInfo;
  max: number;
  open: boolean;
  onToggle: () => void;
}) {
  const { t } = useI18n();
  const pct = Math.min(1, Math.max(0, turn.context_pct));
  const barCls = pct > 0.95 ? "bg-rose-500" : pct > 0.8 ? "bg-amber-400" : "bg-sky-400/80";
  const calls = turn.calls_detail ?? [];
  return (
    <div className="rounded-md border border-slate-800/70 bg-slate-900/50 px-1.5 py-1">
      <button type="button" onClick={onToggle} className="w-full cursor-pointer text-left">
        <div className="flex items-center justify-between gap-2 text-[10px]">
          <span className="flex min-w-0 items-center gap-1.5">
            {open ? (
              <ChevronDown className="h-3 w-3 shrink-0 text-slate-500" />
            ) : (
              <ChevronRight className="h-3 w-3 shrink-0 text-slate-500" />
            )}
            <span className="shrink-0 tabular-nums text-slate-300">
              {fmtDay(turn.start_ms)} {fmtHM(turn.start_ms)}
            </span>
            <MiniStackBar tokens={turn.tokens} max={max} w={56} h={8} />
          </span>
          <span className="flex shrink-0 items-center gap-1.5 tabular-nums">
            {turn.compacted && (
              <span className="rounded bg-violet-500/15 px-1 py-px text-[8.5px] text-violet-300 ring-1 ring-violet-400/30">
                {t("ledger.compacted")}
              </span>
            )}
            <span className="text-sky-300">{fmtTokens(turn.total_tokens)}</span>
            <span className="text-emerald-300">${turn.cost_usd.toFixed(3)}</span>
            <span className="text-slate-400">
              {turn.calls} {t("ledger.calls")}
            </span>
          </span>
        </div>
        <div className="mt-1 flex items-center gap-1.5">
          <div className="h-1 flex-1 overflow-hidden rounded-full bg-slate-800">
            <div className={`h-full rounded-full ${barCls}`} style={{ width: `${pct * 100}%` }} />
          </div>
          <span
            className={`shrink-0 text-[9px] tabular-nums ${
              pct > 0.95 ? "text-rose-300" : pct > 0.8 ? "text-amber-300" : "text-slate-500"
            }`}
          >
            {t("ledger.ctx_fill", { pct: (pct * 100).toFixed(0) })}
          </span>
        </div>
      </button>

      {open && (
        <div className="mt-1 max-h-44 space-y-0.5 overflow-y-auto border-t border-slate-800/70 pt-1">
          {calls.slice(0, 20).map((call, i) => (
            <div key={`${turn.id}-c${i}`} className="space-y-0.5 text-[9.5px]">
              <div className="flex items-center justify-between gap-2">
                <span className="min-w-0 truncate text-slate-300">
                  {fmtHM(call.at_ms)} · {call.model}
                </span>
                <span className="shrink-0 tabular-nums text-slate-400">
                  {fmtTokens(call.total_tokens)} · ${call.cost_usd.toFixed(3)}
                </span>
              </div>
              <div className="flex items-center justify-between gap-2 text-[9px] text-slate-500">
                <span className="min-w-0 truncate">
                  {call.duration_ms != null ? `${(call.duration_ms / 1000).toFixed(1)}s · ` : ""}
                  {call.tools && call.tools.length > 0 ? call.tools.join(", ") : "-"}
                </span>
                <span className="shrink-0 tabular-nums">{fmtTokens(call.context_used)} ctx</span>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
