import { RefreshCw, Search } from "lucide-react";
import { useI18n } from "../../../i18n";
import type { AgentKind } from "../../../types";
import { getAgentMeta } from "../../AgentBadge";

export type SortMode = "date" | "active";

interface Props {
  sortMode: SortMode;
  onChangeSort: (mode: SortMode) => void;
  totalCount: number;
  agentFilter: AgentKind | "all";
  onChangeAgent: (agent: AgentKind | "all") => void;
  sources: AgentKind[];
  projectFilter: string;
  onChangeProject: (project: string) => void;
  projects: string[];
  query: string;
  onChangeQuery: (q: string) => void;
  loading: boolean;
  onRefresh: () => void;
}

export function SessionsFilterControls({
  sortMode,
  onChangeSort,
  totalCount,
  agentFilter,
  onChangeAgent,
  sources,
  projectFilter,
  onChangeProject,
  projects,
  query,
  onChangeQuery,
  loading,
  onRefresh,
}: Props) {
  const { t } = useI18n();

  return (
    <>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="hud-segmented">
          {(["date", "active"] as const).map((m) => (
            <button
              key={m}
              type="button"
              data-selected={sortMode === m ? "true" : "false"}
              onClick={() => onChangeSort(m)}
            >
              {t(m === "date" ? "sessions.sort_date" : "sessions.sort_active")}
            </button>
          ))}
        </div>
        <span className="hud-tabular text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
          {t("sessions.count_in_days", { days: 30, count: totalCount })}
        </span>
        <div className="flex items-center gap-1.5">
          <select
            value={agentFilter}
            onChange={(e) => onChangeAgent(e.target.value as AgentKind | "all")}
            className="rounded-lg border px-2 py-1 text-[11px] outline-none"
            style={{
              backgroundColor: "var(--hud-card)",
              borderColor: "var(--hud-border)",
              color: "var(--hud-text)",
            }}
          >
            <option value="all">{t("sessions.all_sources")}</option>
            {sources.map((a) => (
              <option key={a} value={a}>
                {getAgentMeta(a).label}
              </option>
            ))}
          </select>
          <button
            type="button"
            onClick={onRefresh}
            disabled={loading}
            className="rounded-lg border p-1.5 cursor-pointer hover:opacity-80 disabled:opacity-50"
            style={{
              backgroundColor: "var(--hud-card)",
              borderColor: "var(--hud-border)",
              color: "var(--hud-text-muted)",
            }}
            title={t("quota.refresh")}
          >
            <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} />
          </button>
        </div>
      </div>

      <div className="grid grid-cols-2 gap-2">
        <select
          value={projectFilter}
          onChange={(e) => onChangeProject(e.target.value)}
          className="rounded-lg border px-2.5 py-1.5 text-[11.5px] outline-none"
          style={{
            backgroundColor: "var(--hud-card)",
            borderColor: "var(--hud-border)",
            color: "var(--hud-text)",
          }}
        >
          <option value="all">{t("sessions.all_projects")}</option>
          {projects.map((p) => (
            <option key={p} value={p}>
              {p}
            </option>
          ))}
        </select>
        <div className="relative">
          <Search
            className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2"
            style={{ color: "var(--hud-text-muted)" }}
          />
          <input
            type="text"
            value={query}
            onChange={(e) => onChangeQuery(e.target.value)}
            placeholder={t("sessions.search_placeholder")}
            className="w-full rounded-lg border py-1.5 pl-8 pr-2.5 text-[11.5px] outline-none"
            style={{
              backgroundColor: "var(--hud-card)",
              borderColor: "var(--hud-border)",
              color: "var(--hud-text)",
            }}
          />
        </div>
      </div>
    </>
  );
}
