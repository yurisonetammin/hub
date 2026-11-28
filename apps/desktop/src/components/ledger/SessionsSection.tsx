import { useState } from "react";
import { History } from "lucide-react";
import { api } from "../../api";
import { useI18n } from "../../i18n";
import { getAgentMeta } from "../AgentBadge";
import type { SessionUsageRef } from "../../types";
import { SectionHead, fmtTokens, relTime, useResource } from "./common";
import { SessionDetail } from "./SessionDetail";

export function SessionsSection() {
  const { t } = useI18n();
  const [openKey, setOpenKey] = useState<string | null>(null);
  const { data, loading, refresh } = useResource<SessionUsageRef[]>(
    () => api.ledgerSessionUsage(40),
    [],
  );
  const rows = data ?? [];
  // Group subagent sessions under their parent when the parent is in the list;
  // orphans (parent absent) stay top-level. Numbers are each session's own.
  const listed = new Set(rows.map((r) => r.session_id));
  const childrenOf = new Map<string, SessionUsageRef[]>();
  const tops: SessionUsageRef[] = [];
  for (const r of rows) {
    const pid = r.parent_session_id;
    if (pid && pid !== r.session_id && listed.has(pid)) {
      const arr = childrenOf.get(pid);
      if (arr) arr.push(r);
      else childrenOf.set(pid, [r]);
    } else {
      tops.push(r);
    }
  }
  const renderRow = (r: SessionUsageRef, isChild: boolean) => {
    const key = `${r.agent}:${r.session_id}`;
    const open = openKey === key;
    const meta = getAgentMeta(r.agent);
    const kids = childrenOf.get(r.session_id) ?? [];
    return (
      <div key={key}>
        <button
          type="button"
          onClick={() => setOpenKey(open ? null : key)}
          className={`w-full cursor-pointer rounded-lg px-1.5 py-1 text-left hover:bg-slate-800/60 ${isChild ? "opacity-80" : ""}`}
        >
          <div className="flex items-center justify-between gap-2 text-[11px]">
            <span className="flex min-w-0 items-center gap-1.5">
              {isChild ? (
                <span className="shrink-0 text-[9px] leading-none text-slate-500">↳</span>
              ) : null}
              <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${meta.badgeBg} ring-1 ${meta.ring}`} />
              {isChild && (
                <span className="shrink-0 rounded bg-slate-800/80 px-1 py-px text-[8.5px] text-slate-400">
                  {t("ledger.sub_agent")}
                </span>
              )}
              <span className={`truncate font-medium ${isChild ? "text-slate-400" : "text-slate-200"}`}>
                {r.project}
              </span>
              <span className="truncate text-[9.5px] text-slate-500">{r.model}</span>
              {!isChild && kids.length > 0 && (
                <span className="shrink-0 text-[9px] text-slate-500">
                  {t("ledger.sub_agents_count", { n: kids.length })}
                </span>
              )}
            </span>
            <span className="flex shrink-0 items-center gap-2 text-[10px] tabular-nums text-slate-300">
              <span className="text-sky-300" title={t("ledger.total_tokens")}>{fmtTokens(r.total_tokens)}</span>
              <span className="text-emerald-300" title={t("ledger.total_cost")}>${r.cost_usd.toFixed(2)}</span>
              <span className="text-slate-400" title={t("ledger.calls")}>{r.calls}</span>
              <span className="text-amber-300/90" title={t("ledger.cache_hit")}>{(r.cache_hit_rate * 100).toFixed(0)}%</span>
              <span className="text-slate-500" title={t("ledger.last_active")}>{relTime(r.last_at_ms, t)}</span>
            </span>
          </div>
        </button>
        {open && <SessionDetail agent={r.agent} sessionId={r.session_id} refs={rows} />}
        {kids.length > 0 && (
          <div className="ml-4 space-y-0.5 border-l border-slate-800/80 pl-1">
            {kids.map((c) => renderRow(c, true))}
          </div>
        )}
      </div>
    );
  };
  return (
    <section className="space-y-1 rounded-xl border border-slate-800 bg-slate-900/75 p-3">
      <SectionHead
        icon={<History className="h-3.5 w-3.5 text-sky-300" />}
        title={t("ledger.sessions")}
        hint={`${rows.length}`}
        onRefresh={refresh}
        loading={loading}
      />
      {rows.length === 0 ? (
        <div className="py-3 text-center text-[11px] text-slate-500">{t("ledger.no_data")}</div>
      ) : (
        tops.map((r) => renderRow(r, false))
      )}
    </section>
  );
}
