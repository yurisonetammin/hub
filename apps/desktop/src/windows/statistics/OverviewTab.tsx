import { useEffect, useMemo, useState } from "react";
import { api } from "../../api";
import { useResource } from "../../components/ledger/common";
import { ActivityCard } from "../../components/statistics/ActivityCard";
import { AgentCardsGrid } from "../../components/statistics/AgentCardsGrid";
import { AgentDonutCard } from "../../components/statistics/AgentDonutCard";
import { FiguresRow } from "../../components/statistics/FiguresRow";
import { FilterBar } from "../../components/statistics/FilterBar";
import { PlanListCard } from "../../components/statistics/PlanListCard";
import { UsageStackedChart } from "../../components/statistics/UsageStackedChart";
import type { HudSnapshotEx } from "../../screenTypes";
import type { HeatmapResponse, LedgerRange, StatisticsResponse } from "../../types";

export interface OverviewTabProps {
  snapshot: HudSnapshotEx;
  light: boolean;
  refreshTick: number;
  onDataChange?: (payload: {
    data: StatisticsResponse | null;
    range: LedgerRange;
    day: string | null;
  }) => void;
}

export function OverviewTab({
  snapshot,
  light,
  refreshTick,
  onDataChange,
}: OverviewTabProps) {
  const [range, setRange] = useState<LedgerRange>("last30d");
  const [selectedDay, setSelectedDay] = useState<string | null>(null);
  const [selectedAgent, setSelectedAgent] = useState<string | null>(null);
  const [selectedModel, setSelectedModel] = useState<string | null>(null);
  const [excludeCacheRead, setExcludeCacheRead] = useState(true);

  const rangeRes = useResource<StatisticsResponse>(
    () =>
      api.ledgerStatistics({
        range,
        day: selectedDay,
        agent: selectedAgent,
        model: selectedModel,
        exclude_cache_read: excludeCacheRead,
      }),
    [range, selectedDay, selectedAgent, selectedModel, excludeCacheRead, refreshTick],
  );

  // Full 1-year daily buckets for the 52-week calendar & streak strip.
  const yearRes = useResource<StatisticsResponse>(
    () =>
      api.ledgerStatistics({
        range: "last1y",
        bucket_minutes: 1440,
        agent: selectedAgent,
        exclude_cache_read: excludeCacheRead,
      }),
    [selectedAgent, excludeCacheRead, refreshTick],
  );

  // Unfiltered 1-year agent list so agent pills stay stable when filtering one agent.
  const allAgentsRes = useResource<StatisticsResponse>(
    () =>
      api.ledgerStatistics({
        range: "last1y",
        bucket_minutes: 10080,
        exclude_cache_read: excludeCacheRead,
      }),
    [excludeCacheRead, refreshTick],
  );

  const heatmapRes = useResource<HeatmapResponse>(
    () => api.ledgerHeatmap(),
    [refreshTick],
  );

  useEffect(() => {
    onDataChange?.({ data: rangeRes.data, range, day: selectedDay });
  }, [rangeRes.data, range, selectedDay, onDataChange]);

  const availableAgents = useMemo(() => {
    const source = allAgentsRes.data?.agent_details ?? rangeRes.data?.agent_details ?? [];
    return source
      .filter((a) => a.selected_tokens > 0 || a.tokens.input + a.tokens.output > 0)
      .map((a) => a.agent);
  }, [allAgentsRes.data, rangeRes.data]);

  const handleSelectAgent = (agent: string | null) => {
    setSelectedAgent(agent);
    setSelectedModel(null);
  };

  const handleChangeRange = (next: LedgerRange) => {
    setSelectedDay(null);
    setRange(next);
  };

  const handleSelectDay = (day: string) => {
    setSelectedDay((cur) => (cur === day ? null : day));
  };

  const focus = useMemo(() => {
    if (!rangeRes.data || (range === "last1y" && !selectedDay)) return null;
    return { fromMs: rangeRes.data.from_ms, toMs: rangeRes.data.to_ms };
  }, [rangeRes.data, range, selectedDay]);

  return (
    <div className="space-y-4 pb-8">
      <FilterBar
        agents={availableAgents}
        selectedAgent={selectedAgent}
        onSelectAgent={handleSelectAgent}
        excludeCacheRead={excludeCacheRead}
        onChangeExcludeCacheRead={setExcludeCacheRead}
        range={range}
        onChangeRange={handleChangeRange}
        selectedDay={selectedDay}
        onClearDay={() => setSelectedDay(null)}
        light={light}
      />

      <FiguresRow
        snapshot={snapshot}
        data={rangeRes.data}
        range={range}
        selectedDay={selectedDay}
        selectedAgent={selectedAgent}
        light={light}
      />

      <ActivityCard
        yearData={yearRes.data}
        heatmap={heatmapRes.data}
        selectedDay={selectedDay}
        onSelectDay={handleSelectDay}
        focus={focus}
        light={light}
      />

      {/* Middle 2:1 Grid: Stacked Bar Chart + Agent Share Donut */}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-12">
        <div className="lg:col-span-8 flex flex-col [&>*]:flex-1">
          <UsageStackedChart
            data={rangeRes.data}
            range={range}
            selectedDay={selectedDay}
            availableAgents={availableAgents}
            selectedAgent={selectedAgent}
            onSelectAgent={handleSelectAgent}
            selectedModel={selectedModel}
            onSelectModel={setSelectedModel}
            light={light}
          />
        </div>
        <div className="lg:col-span-4 flex flex-col [&>*]:flex-1">
          <AgentDonutCard
            data={rangeRes.data}
            selectedAgent={selectedAgent}
            excludeCacheRead={excludeCacheRead}
            light={light}
          />
        </div>
      </div>

      <PlanListCard
        snapshot={snapshot}
        data={rangeRes.data}
        selectedAgent={selectedAgent}
        light={light}
      />

      <AgentCardsGrid
        data={rangeRes.data}
        excludeCacheRead={excludeCacheRead}
        light={light}
      />
    </div>
  );
}
