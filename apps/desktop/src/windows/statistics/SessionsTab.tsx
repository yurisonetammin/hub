import { useMemo, useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { api } from "../../api";
import { getAgentMeta } from "../../components/AgentBadge";
import { useResource } from "../../components/ledger/common";
import { ContextChart } from "../../components/statistics/sessions/ContextChart";
import { SessionDetailFigures } from "../../components/statistics/sessions/SessionDetailFigures";
import { SessionDetailHeader } from "../../components/statistics/sessions/SessionDetailHeader";
import { SessionListRow } from "../../components/statistics/sessions/SessionListRow";
import {
  SessionsFilterControls,
  type SortMode,
} from "../../components/statistics/sessions/SessionsFilterControls";
import { TodayCard } from "../../components/statistics/sessions/TodayCard";
import { SubagentTimeline } from "../../components/statistics/sessions/SubagentTimeline";
import { TokenBreakdownCard } from "../../components/statistics/sessions/TokenBreakdownCard";
import { TurnBarsChart } from "../../components/statistics/sessions/TurnBarsChart";
import {
  dateBucketFor,
  folderTail,
  resolveSessionPath,
  resolveSessionTitle,
  type DateBucket,
} from "../../components/statistics/sessions/sessionHelpers";
import { useI18n } from "../../i18n";
import type { HudSnapshotEx } from "../../screenTypes";
import type { AgentKind, SessionUsageDetail, SessionUsageRef } from "../../types";

export interface SessionsTabProps {
  snapshot: HudSnapshotEx;
  light: boolean;
  refreshTick: number;
  onToast?: (msg: string) => void;
}

export function SessionsTab({ snapshot, light, refreshTick, onToast }: SessionsTabProps) {
  const { t } = useI18n();
  const [sortMode, setSortMode] = useState<SortMode>("date");
  const [agentFilter, setAgentFilter] = useState<AgentKind | "all">("all");
  const [projectFilter, setProjectFilter] = useState<string>("all");
  const [query, setQuery] = useState("");
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [collapsedGroups, setCollapsedGroups] = useState<Record<DateBucket, boolean>>({
    today: false,
    yesterday: false,
    earlier: false,
  });

  const { data, loading, refresh } = useResource<SessionUsageRef[]>(
    () => api.ledgerSessionUsage(260),
    [refreshTick],
  );

  const now = snapshot.generated_at_ms ?? Date.now();
  const rows = useMemo(() => (data ?? []).filter((r) => !r.parent_session_id), [data]);

  const liveById = useMemo(() => {
    const map = new Map<string, (typeof snapshot.sessions)[number]>();
    for (const s of snapshot.sessions) map.set(`${s.agent}:${s.id}`, s);
    return map;
  }, [snapshot.sessions]);

  const sources = useMemo(() => [...new Set(rows.map((r) => r.agent))], [rows]);
  const projects = useMemo(() => {
    const set = new Set<string>();
    for (const r of rows) {
      const p = folderTail(resolveSessionPath(r, liveById.get(`${r.agent}:${r.session_id}`)));
      if (p) set.add(p);
    }
    return [...set];
  }, [rows, liveById]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = rows.filter((r) => {
      if (agentFilter !== "all" && r.agent !== agentFilter) return false;
      const live = liveById.get(`${r.agent}:${r.session_id}`);
      const fullPath = resolveSessionPath(r, live);
      const tail = folderTail(fullPath);
      if (projectFilter !== "all" && tail !== projectFilter) return false;
      if (!q) return true;
      const title = resolveSessionTitle(r, live).toLowerCase();
      return (
        title.includes(q) ||
        fullPath.toLowerCase().includes(q) ||
        r.model.toLowerCase().includes(q) ||
        r.session_id.toLowerCase().includes(q) ||
        getAgentMeta(r.agent).label.toLowerCase().includes(q)
      );
    });
    if (sortMode === "active") {
      return [...list].sort(
        (a, b) => b.total_tokens - a.total_tokens || b.last_at_ms - a.last_at_ms,
      );
    }
    return [...list].sort((a, b) => b.last_at_ms - a.last_at_ms);
  }, [rows, agentFilter, projectFilter, query, sortMode, liveById]);

  const selected = useMemo(() => {
    if (selectedKey) {
      const hit = filtered.find((r) => `${r.agent}:${r.session_id}` === selectedKey);
      if (hit) return hit;
      const child = data?.find((r) => r.parent_session_id && `${r.agent}:${r.session_id}` === selectedKey);
      if (child) return child;
    }
    return filtered[0] ?? null;
  }, [filtered, selectedKey, data]);

  const { data: detail } = useResource<SessionUsageDetail | null>(
    () =>
      selected
        ? api.ledgerSessionDetail(selected.agent, selected.session_id)
        : Promise.resolve(null),
    [selected?.agent, selected?.session_id, refreshTick],
  );

  const todayRows = useMemo(
    () => filtered.filter((r) => dateBucketFor(r.last_at_ms, now) === "today"),
    [filtered, now],
  );

  const grouped = useMemo(() => {
    const groups: Record<DateBucket, SessionUsageRef[]> = {
      today: [],
      yesterday: [],
      earlier: [],
    };
    for (const r of filtered) groups[dateBucketFor(r.last_at_ms, now)].push(r);
    return groups;
  }, [filtered, now]);

  const groupLabels: Record<DateBucket, string> = {
    today: t("sessions.group_today"),
    yesterday: t("sessions.group_yesterday"),
    earlier: t("sessions.group_earlier"),
  };

  return (
    <div className="grid h-[calc(100vh-84px)] min-h-[540px] grid-cols-1 gap-4 py-3.5 lg:grid-cols-12">
      {/* Left column: Controls + Today summary + Session list */}
      <section className="flex flex-col gap-2.5 overflow-hidden lg:col-span-6">
        <SessionsFilterControls
          sortMode={sortMode}
          onChangeSort={setSortMode}
          totalCount={filtered.length}
          agentFilter={agentFilter}
          onChangeAgent={setAgentFilter}
          sources={sources}
          projectFilter={projectFilter}
          onChangeProject={setProjectFilter}
          projects={projects}
          query={query}
          onChangeQuery={setQuery}
          loading={loading}
          onRefresh={refresh}
        />

        <div className="flex-1 space-y-2.5 overflow-y-auto pr-1 hud-scroll">
          {todayRows.length > 0 && (
            <TodayCard
              todayRows={todayRows}
              liveById={liveById}
              selectedKey={selected ? `${selected.agent}:${selected.session_id}` : null}
              onSelect={(r) => setSelectedKey(`${r.agent}:${r.session_id}`)}
            />
          )}

          {filtered.length === 0 ? (
            <div className="py-10 text-center text-[12px]" style={{ color: "var(--hud-text-muted)" }}>
              {t("ledger.no_sessions")}
            </div>
          ) : sortMode === "active" ? (
            <div className="space-y-1.5">
              {filtered.map((row) => {
                const key = `${row.agent}:${row.session_id}`;
                return (
                  <SessionListRow
                    key={key}
                    row={row}
                    live={liveById.get(key)}
                    selected={selected?.session_id === row.session_id && selected?.agent === row.agent}
                    light={light}
                    now={now}
                    onSelect={() => setSelectedKey(key)}
                  />
                );
              })}
            </div>
          ) : (
            (["today", "yesterday", "earlier"] as const).map((bucket) => {
              const items = grouped[bucket];
              if (items.length === 0) return null;
              const collapsed = collapsedGroups[bucket];
              return (
                <div key={bucket} className="space-y-1.5">
                  <div className="flex items-center justify-between px-1 text-[10.5px]">
                    <button
                      type="button"
                      onClick={() =>
                        setCollapsedGroups((cur) => ({ ...cur, [bucket]: !cur[bucket] }))
                      }
                      className="inline-flex cursor-pointer items-center gap-1 font-medium"
                      style={{ color: "var(--hud-text-secondary)" }}
                    >
                      {collapsed ? (
                        <ChevronRight className="h-3 w-3" />
                      ) : (
                        <ChevronDown className="h-3 w-3" />
                      )}
                      <span>{groupLabels[bucket]}</span>
                      <span style={{ color: "var(--hud-text-muted)" }}>{items.length}</span>
                    </button>
                  </div>
                  {!collapsed && (
                    <div className="space-y-1.5">
                      {items.map((row) => {
                        const key = `${row.agent}:${row.session_id}`;
                        return (
                          <SessionListRow
                            key={key}
                            row={row}
                            live={liveById.get(key)}
                            selected={selected?.session_id === row.session_id && selected?.agent === row.agent}
                            light={light}
                            now={now}
                            onSelect={() => setSelectedKey(key)}
                          />
                        );
                      })}
                    </div>
                  )}
                </div>
              );
            })
          )}
        </div>
      </section>

      {/* Right column: Full 0.7.1 Session Detail */}
      <section className="flex flex-col gap-3 overflow-y-auto pr-1 hud-scroll lg:col-span-6">
        {selected ? (
          <>
            <SessionDetailHeader
              selected={selected}
              detail={detail}
              live={liveById.get(`${selected.agent}:${selected.session_id}`)}
              light={light}
              now={now}
              onToast={onToast}
            />
            <SessionDetailFigures selected={selected} detail={detail} />
            <TurnBarsChart turns={detail?.turns ?? []} />
            <ContextChart
              turns={detail?.turns ?? []}
              contextWindow={detail?.context_window || selected.context_window || 0}
            />
            <TokenBreakdownCard tokens={detail?.totals.tokens ?? selected.tokens} />
            <SubagentTimeline selected={selected} rows={data ?? []} onSelect={(row) => setSelectedKey(`${row.agent}:${row.session_id}`)} />
          </>
        ) : (
          <div
            className="hud-settings-card flex h-full items-center justify-center p-8 text-center text-[12px]"
            style={{ color: "var(--hud-text-muted)" }}
          >
            {t("stats.select_session_hint")}
          </div>
        )}
      </section>
    </div>
  );
}
