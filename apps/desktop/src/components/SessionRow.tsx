import {
  AlertOctagon,
  Clock,
  CornerDownRight,
  ExternalLink,
  GitBranch,
  Layers,
  Minimize2,
  Wrench,
} from "lucide-react";
import { useI18n } from "../i18n";
import type { SessionView } from "../types";
import { AgentIcon, SOURCE_LABEL, STATUS_META, getAgentMeta } from "./AgentBadge";

interface Props {
  session: SessionView;
  onJump: (sessionId: string) => void;
  indented?: boolean;
}

function fmtContext(tokens: number): string {
  if (tokens >= 1_000_000) return `${(tokens / 1_000_000).toFixed(1)}M`;
  if (tokens >= 1_000) return `${Math.round(tokens / 1_000)}K`;
  return `${tokens}`;
}

function fmtDuration(ms: number): string {
  if (ms >= 60_000) return `${(ms / 60_000).toFixed(1)}m`;
  if (ms >= 1_000) return `${(ms / 1_000).toFixed(1)}s`;
  return `${ms}ms`;
}

export function SessionRow({ session, onJump, indented = false }: Props) {
  const { t } = useI18n();
  const agent = getAgentMeta(session.agent);
  const status = STATUS_META[session.status];
  const isChild = Boolean(session.parent_session_id);
  const subCount = session.subagent_count ?? 0;
  const activeTools = session.active_tools ?? [];

  const diffSec = Math.max(0, Math.floor((Date.now() - session.updated_at_ms) / 1000));
  const ageText =
    diffSec < 60
      ? t("session.age_sec", { n: diffSec })
      : diffSec < 3600
      ? t("session.age_min", { n: Math.floor(diffSec / 60) })
      : t("session.age_hour", { n: Math.floor(diffSec / 3600) });

  const hasMetaRow =
    Boolean(session.model) ||
    subCount > 0 ||
    Boolean(session.compacted) ||
    Boolean(session.rate_limited) ||
    session.context_window != null ||
    session.last_duration_ms != null ||
    activeTools.length > 0;

  return (
    <div
      data-hud-session={session.id}
      className={`group rounded-xl border transition p-2.5 ${
        indented || isChild
          ? "ml-4 border-l-2 border-l-sky-500/45 border-slate-800/80 bg-slate-900/60 hover:border-slate-700 hover:bg-slate-900/85"
          : "border-slate-800/90 bg-slate-900/75 hover:border-slate-700 hover:bg-slate-900/95"
      } ${session.rate_limited ? "ring-1 ring-rose-500/40" : ""}`}
    >
      <div className="flex items-start justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          {isChild && (
            <CornerDownRight
              className="h-3.5 w-3.5 shrink-0 text-sky-400/75"
              aria-label={t("session.subagent_child")}
            />
          )}
          <div
            className={`relative flex h-7 w-7 shrink-0 items-center justify-center rounded-lg ring-1 ${agent.badgeBg} ${agent.badgeText} ${agent.ring}`}
          >
            <AgentIcon agent={session.agent} size={15} />
            <span
              className={`absolute -bottom-0.5 -right-0.5 h-2.5 w-2.5 rounded-full ring-2 ring-slate-950 ${status.dotClass}`}
            />
          </div>

          <div className="min-w-0">
            <div className="flex items-center gap-1.5 min-w-0">
              <span className="truncate text-xs font-semibold text-slate-100">
                {session.title}
              </span>
              {session.client_surface && (
                <span className="shrink-0 rounded border border-sky-400/25 bg-sky-500/12 px-1 py-0.2 text-[9.5px] font-medium text-sky-300">
                  {session.client_surface}
                </span>
              )}
              <span className="shrink-0 rounded bg-slate-800 px-1 py-0.2 text-[10px] text-slate-400">
                {SOURCE_LABEL[session.source]}
              </span>
            </div>
            <div className="flex items-center gap-1.5 text-[10.5px] text-slate-400">
              <span>{agent.label}</span>
              {isChild && (
                <>
                  <span>·</span>
                  <span className="text-sky-300/85" title={session.parent_session_id ?? undefined}>
                    {t("session.subagent_child")}
                  </span>
                </>
              )}
              <span>·</span>
              <span className="tabular-nums">{ageText}</span>
            </div>
          </div>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          <span
            className={`rounded-md border px-1.5 py-0.5 text-[10px] font-medium ${status.pillClass}`}
          >
            {t(`status.${session.status}`)}
          </span>
          <button
            type="button"
            onClick={() => onJump(session.id)}
            className="inline-flex items-center gap-1 rounded-md border border-slate-700/80 bg-slate-800/80 hover:bg-slate-700 px-1.5 py-0.5 text-[10.5px] text-slate-200 transition cursor-pointer"
            title={t("session.jump_tip")}
          >
            <ExternalLink className="h-3 w-3" />
            {t("session.jump")}
          </button>
        </div>
      </div>

      {hasMetaRow && (
        <div className="mt-1.5 flex flex-wrap items-center gap-1 text-[10px]">
          {session.rate_limited && (
            <span className="inline-flex items-center gap-0.5 rounded border border-rose-400/45 bg-rose-500/20 px-1.5 py-0.2 font-semibold text-rose-200">
              <AlertOctagon className="h-2.5 w-2.5" />
              {t("session.rate_limited")}
            </span>
          )}
          {session.model && (
            <span
              className="max-w-[140px] truncate rounded border border-slate-700/80 bg-slate-950/75 px-1.5 py-0.2 font-mono text-slate-200"
              title={session.model}
            >
              {session.model}
            </span>
          )}
          {subCount > 0 && (
            <span className="inline-flex items-center gap-0.5 rounded border border-violet-400/30 bg-violet-500/15 px-1.5 py-0.2 font-medium text-violet-200">
              <GitBranch className="h-2.5 w-2.5" />
              {t("session.subagent_badge", { count: subCount })}
            </span>
          )}
          {session.compacted && (
            <span className="inline-flex items-center gap-0.5 rounded border border-indigo-400/30 bg-indigo-500/15 px-1.5 py-0.2 text-indigo-200">
              <Minimize2 className="h-2.5 w-2.5" />
              {t("session.compacted")}
            </span>
          )}
          {session.context_window != null && session.context_window > 0 && (
            <span className="inline-flex items-center gap-0.5 rounded bg-slate-800/80 px-1.5 py-0.2 tabular-nums text-slate-400">
              <Layers className="h-2.5 w-2.5" />
              {t("session.ctx_label", { size: fmtContext(session.context_window) })}
            </span>
          )}
          {session.last_duration_ms != null && session.last_duration_ms > 0 && (
            <span className="inline-flex items-center gap-0.5 rounded bg-slate-800/80 px-1.5 py-0.2 tabular-nums text-slate-400">
              <Clock className="h-2.5 w-2.5" />
              {fmtDuration(session.last_duration_ms)}
            </span>
          )}
          {activeTools.length > 0 && (
            <span
              className="inline-flex max-w-[120px] items-center gap-0.5 truncate rounded bg-sky-500/12 px-1.5 py-0.2 font-mono text-sky-300"
              title={activeTools.join(", ")}
            >
              <Wrench className="h-2.5 w-2.5 shrink-0" />
              <span className="truncate">{activeTools.slice(0, 2).join(", ")}</span>
            </span>
          )}
        </div>
      )}

      <div className="mt-1.5 truncate text-[11.5px] text-slate-300/90">
        {session.activity}
      </div>
    </div>
  );
}
