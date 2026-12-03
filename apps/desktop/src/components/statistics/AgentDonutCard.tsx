import { useState } from "react";
import { ArrowLeft } from "lucide-react";
import { AgentIcon, getAgentMeta } from "../AgentBadge";
import { useI18n } from "../../i18n";
import type { AgentKind, AgentUsageDetail, StatisticsResponse } from "../../types";
import {
  agentColor,
  arcPath,
  compactTokens,
  fmtDualCost,
  fmtMoney,
  pickLang,
} from "./statsHelpers";

export interface AgentDonutCardProps {
  data: StatisticsResponse | null;
  selectedAgent: string | null;
  excludeCacheRead: boolean;
  light: boolean;
}

const SIZE = 132;
const GAP_RAD = 0.028;
const MAX_AGENTS = 5;
const MAX_MODELS = 6;

interface SliceItem {
  id: string;
  name: string;
  value: number;
  color: string;
  detail: string;
  isAgent: boolean;
}

export function AgentDonutCard({
  data,
  selectedAgent,
  excludeCacheRead,
  light,
}: AgentDonutCardProps) {
  const { t, resolvedLang } = useI18n();
  const [drilledAgent, setDrilledAgent] = useState<string | null>(null);
  const [hoveredId, setHoveredId] = useState<string | null>(null);

  const activeAgents = (data?.agent_details ?? []).filter((a) => a.selected_tokens > 0);
  const effectiveAgentId = selectedAgent ?? drilledAgent;
  const opened: AgentUsageDetail | undefined = effectiveAgentId
    ? activeAgents.find((a) => a.agent === effectiveAgentId)
    : undefined;

  const modelSelectedTokens = (m: AgentUsageDetail["models"][number]) =>
    excludeCacheRead
      ? Math.max(0, m.total_tokens - m.tokens.cache_read)
      : m.total_tokens;

  const mixBase = light ? "#ffffff" : "#2c2c2e";

  const items: SliceItem[] = opened
    ? opened.models
        .map((m) => ({ m, val: modelSelectedTokens(m) }))
        .filter((x) => x.val > 0)
        .sort((a, b) => b.val - a.val)
        .slice(0, MAX_MODELS)
        .map(({ m, val }, idx) => ({
          id: m.model,
          name: m.model,
          value: val,
          color: `color-mix(in srgb, ${agentColor(opened.agent)} ${Math.max(25, 100 - idx * 14)}%, ${mixBase})`,
          detail: `${fmtMoney(m.cost_usd, "USD")} · ${m.calls} ${t("ledger.calls")}`,
          isAgent: false,
        }))
    : activeAgents.map((a) => ({
        id: a.agent,
        name: getAgentMeta(a.agent).label,
        value: a.selected_tokens,
        color: agentColor(a.agent),
        detail: `${fmtDualCost(a.cost_usd, a.cost_cny)} · ${a.session_count} ${t("stats.kpi_sessions")}`,
        isAgent: true,
      }));

  const whole = opened
    ? Math.max(1, opened.selected_tokens)
    : Math.max(1, data?.selected_tokens ?? 0);

  const visibleLegend = opened ? items : items.slice(0, MAX_AGENTS);
  const overflowCount = !opened ? Math.max(0, items.length - MAX_AGENTS) : 0;
  const overflowTokens = !opened
    ? items.slice(MAX_AGENTS).reduce((sum, s) => sum + s.value, 0)
    : 0;
  const overflowPct =
    overflowCount > 0 ? Math.max(1, Math.round((overflowTokens / whole) * 100)) : 0;

  const centerTokens = opened ? opened.selected_tokens : data?.selected_tokens ?? 0;
  const centerCost = opened
    ? fmtDualCost(opened.cost_usd, opened.cost_cny)
    : fmtDualCost(data?.cost_usd_only ?? 0, data?.cost_cny_only ?? 0);

  const r = SIZE / 2;
  const sliceSum = Math.max(
    1,
    items.reduce((sum, item) => sum + item.value, 0),
  );
  let angle = 0;

  return (
    <section className="hud-settings-card flex flex-col gap-3 px-4 py-3.5 min-w-0">
      {/* Header */}
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <h2 className="truncate text-[13.5px] font-semibold leading-snug">
            {opened
              ? `${getAgentMeta(opened.agent).label} · ${pickLang(resolvedLang, "模型", "Models", "モデル")}`
              : t("stats.donut_title")}
          </h2>
          <p className="mt-0.5 truncate text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
            {opened
              ? pickLang(
                  resolvedLang,
                  "该 Agent 的模型 Token 占比",
                  "Share of this agent's tokens by model",
                  "このエージェントのモデル別 Token 割合",
                )
              : t("stats.donut_subtitle")}
          </p>
        </div>

        {opened && !selectedAgent && (
          <button
            type="button"
            onClick={() => {
              setDrilledAgent(null);
              setHoveredId(null);
            }}
            className="inline-flex shrink-0 items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium transition cursor-pointer hover:opacity-80"
            style={{
              background: "var(--hud-meter-track)",
              color: "var(--hud-text-secondary)",
            }}
          >
            <ArrowLeft className="h-3 w-3" />
            <span>{t("stats.all_agents")}</span>
          </button>
        )}
      </div>

      {/* Body: Donut + Legend */}
      {!data ? (
        <div className="flex items-center gap-4 py-3">
          <div
            className="h-[132px] w-[132px] shrink-0 rounded-full animate-pulse"
            style={{ border: "18px solid var(--hud-meter-track)" }}
          />
          <div className="flex-1 space-y-3">
            {[0, 1, 2, 3].map((i) => (
              <div
                key={i}
                className="h-4 w-3/4 rounded animate-pulse"
                style={{ background: "var(--hud-meter-track)" }}
              />
            ))}
          </div>
        </div>
      ) : items.length === 0 ? (
        <div
          className="flex flex-1 items-center justify-center py-10 text-[12px]"
          style={{ color: "var(--hud-text-muted)" }}
        >
          {t("ledger.no_data")}
        </div>
      ) : (
        <div className="flex flex-col items-center gap-4 sm:flex-row sm:items-center min-w-0 flex-1">
          <svg
            width={SIZE}
            height={SIZE}
            className="block shrink-0 overflow-visible"
            onMouseLeave={() => setHoveredId(null)}
            role="img"
            aria-label={t("stats.donut_title")}
          >
            {items.map((item) => {
              const sweep = (item.value / sliceSum) * Math.PI * 2;
              const start = angle;
              angle += sweep;
              if (sweep <= 0.002) return null;
              const gap = items.length > 1 ? Math.min(GAP_RAD, sweep / 3) : 0;
              const lifted = hoveredId === item.id;
              return (
                <path
                  key={item.id}
                  d={arcPath(
                    r,
                    r,
                    lifted ? r + 3 : r,
                    r - 18,
                    start + gap / 2,
                    start + sweep - gap / 2,
                  )}
                  fill={item.color}
                  opacity={hoveredId && !lifted ? 0.35 : 1}
                  style={{
                    transition: "opacity 150ms ease",
                    cursor: item.isAgent ? "pointer" : "default",
                  }}
                  onMouseEnter={() => setHoveredId(item.id)}
                  onClick={() => {
                    if (item.isAgent) {
                      setDrilledAgent(item.id);
                      setHoveredId(null);
                    }
                  }}
                />
              );
            })}
            <text
              x={r}
              y={r - 2}
              textAnchor="middle"
              fontSize={16}
              fontWeight={600}
              fill="var(--hud-text)"
              className="hud-tabular"
            >
              {compactTokens(centerTokens)}
            </text>
            <text
              x={r}
              y={r + 14}
              textAnchor="middle"
              fontSize={10}
              fill="var(--hud-text-muted)"
              className="hud-tabular"
            >
              {centerCost}
            </text>
          </svg>

          {/* Right Legend */}
          <div className="grid w-full min-w-0 flex-1 gap-0.5 self-start">
            {visibleLegend.map((item) => {
              const sharePct = Math.round((item.value / whole) * 100);
              const isHover = hoveredId === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onMouseEnter={() => setHoveredId(item.id)}
                  onMouseLeave={() => setHoveredId(null)}
                  onClick={() => {
                    if (item.isAgent) {
                      setDrilledAgent(item.id);
                      setHoveredId(null);
                    }
                  }}
                  className="grid w-full items-center rounded-md px-1.5 py-1 text-left transition"
                  style={{
                    gridTemplateColumns: "10px minmax(0,1fr) auto",
                    columnGap: 7,
                    background: isHover ? "var(--hud-surface-muted)" : "transparent",
                    cursor: item.isAgent ? "pointer" : "default",
                  }}
                >
                  <span
                    className="h-2.5 w-2.5 rounded-full"
                    style={{ background: item.color }}
                  />
                  <span className="flex items-center gap-1.5 min-w-0">
                    {item.isAgent && (
                      <AgentIcon agent={item.id as AgentKind} size={13} light={light} />
                    )}
                    <span className="truncate text-[12px] font-medium">{item.name}</span>
                  </span>
                  <span className="text-[12px] font-semibold hud-tabular">
                    {compactTokens(item.value)}{" "}
                    <span
                      className="font-normal"
                      style={{ color: "var(--hud-text-muted)" }}
                    >
                      {sharePct}%
                    </span>
                  </span>
                  <span />
                  <span
                    className="col-span-2 truncate text-[10.5px] hud-tabular"
                    style={{ color: "var(--hud-text-muted)" }}
                  >
                    {item.detail}
                  </span>
                </button>
              );
            })}

            {overflowCount > 0 && (
              <span
                className="pl-6 pt-0.5 text-[11px] hud-tabular"
                style={{ color: "var(--hud-text-muted)" }}
              >
                {t("stats.donut_others", { count: overflowCount, pct: overflowPct })}
              </span>
            )}
          </div>
        </div>
      )}
    </section>
  );
}
