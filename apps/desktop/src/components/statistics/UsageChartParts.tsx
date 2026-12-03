import { ChevronDown, ChevronUp, X } from "lucide-react";
import { AgentIcon, getAgentMeta } from "../AgentBadge";
import { useI18n } from "../../i18n";
import type { AgentKind, ModelUsageStat, StatisticsBucket } from "../../types";
import { agentColor, compactTokens, fmtMoney, pickLang } from "./statsHelpers";

export function UsageInlineFilters({
  openFilter,
  setOpenFilter,
  models,
  availableAgents,
  selectedModel,
  onSelectModel,
  selectedAgent,
  onSelectAgent,
  light,
}: {
  openFilter: "model" | "agent" | null;
  setOpenFilter: (next: "model" | "agent" | null) => void;
  models: ModelUsageStat[];
  availableAgents: string[];
  selectedModel: string | null;
  onSelectModel: (model: string | null) => void;
  selectedAgent: string | null;
  onSelectAgent: (agent: string | null) => void;
  light: boolean;
}) {
  const { t, resolvedLang } = useI18n();
  const modelLabel = pickLang(resolvedLang, "模型", "Model", "モデル");
  const agentLabel = pickLang(resolvedLang, "智能体", "Agent", "エージェント");
  const allWord = t("drawer.filter_all");

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2 text-[11.5px]">
        <button
          type="button"
          onClick={() => setOpenFilter(openFilter === "model" ? null : "model")}
          className="inline-flex items-center gap-1 rounded-md px-2 py-1 transition cursor-pointer"
          style={{
            background:
              selectedModel || openFilter === "model"
                ? "var(--hud-meter-track)"
                : "transparent",
            color: selectedModel ? "var(--hud-text)" : "var(--hud-text-secondary)",
            border: "1px solid var(--hud-border-subtle)",
          }}
        >
          <span style={{ color: "var(--hud-text-muted)" }}>{modelLabel} ·</span>
          <span className="max-w-[140px] truncate font-medium">
            {selectedModel ?? allWord}
          </span>
          {openFilter === "model" ? (
            <ChevronUp className="h-3 w-3 opacity-60" />
          ) : (
            <ChevronDown className="h-3 w-3 opacity-60" />
          )}
        </button>

        <button
          type="button"
          onClick={() => setOpenFilter(openFilter === "agent" ? null : "agent")}
          className="inline-flex items-center gap-1 rounded-md px-2 py-1 transition cursor-pointer"
          style={{
            background:
              selectedAgent || openFilter === "agent"
                ? "var(--hud-meter-track)"
                : "transparent",
            color: selectedAgent ? "var(--hud-text)" : "var(--hud-text-secondary)",
            border: "1px solid var(--hud-border-subtle)",
          }}
        >
          <span style={{ color: "var(--hud-text-muted)" }}>{agentLabel} ·</span>
          <span className="font-medium">
            {selectedAgent ? getAgentMeta(selectedAgent).label : allWord}
          </span>
          {openFilter === "agent" ? (
            <ChevronUp className="h-3 w-3 opacity-60" />
          ) : (
            <ChevronDown className="h-3 w-3 opacity-60" />
          )}
        </button>

        {(selectedModel || selectedAgent) && (
          <button
            type="button"
            onClick={() => {
              onSelectModel(null);
              onSelectAgent(null);
            }}
            className="inline-flex items-center gap-0.5 text-[11px] hover:underline cursor-pointer"
            style={{ color: "var(--hud-text-muted)" }}
          >
            <X className="h-3 w-3" />
            {pickLang(resolvedLang, "重置", "Reset", "リセット")}
          </button>
        )}
      </div>

      {openFilter === "model" && (
        <div className="flex flex-wrap gap-1.5 pt-0.5">
          <button
            type="button"
            onClick={() => {
              onSelectModel(null);
              setOpenFilter(null);
            }}
            className="rounded-full px-2.5 py-0.5 text-[11px] cursor-pointer"
            style={{
              background: !selectedModel ? "var(--hud-segment-selected)" : "var(--hud-surface-muted)",
              color: "var(--hud-text)",
            }}
          >
            {allWord}
          </button>
          {models.slice(0, 12).map((m) => {
            const active = selectedModel === m.model;
            return (
              <button
                key={m.model}
                type="button"
                onClick={() => {
                  onSelectModel(active ? null : m.model);
                  setOpenFilter(null);
                }}
                className="inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] hud-tabular cursor-pointer"
                style={{
                  background: active ? "var(--hud-segment-selected)" : "var(--hud-surface-muted)",
                  color: active ? "var(--hud-text)" : "var(--hud-text-secondary)",
                }}
              >
                <span className="max-w-[160px] truncate">{m.model}</span>
                <span style={{ color: "var(--hud-text-muted)" }}>
                  {compactTokens(m.total_tokens)}
                </span>
              </button>
            );
          })}
        </div>
      )}

      {openFilter === "agent" && (
        <div className="flex flex-wrap gap-1.5 pt-0.5">
          <button
            type="button"
            onClick={() => {
              onSelectAgent(null);
              setOpenFilter(null);
            }}
            className="rounded-full px-2.5 py-0.5 text-[11px] cursor-pointer"
            style={{
              background: !selectedAgent ? "var(--hud-segment-selected)" : "var(--hud-surface-muted)",
              color: "var(--hud-text)",
            }}
          >
            {allWord}
          </button>
          {availableAgents.map((ag) => {
            const active = selectedAgent === ag;
            return (
              <button
                key={ag}
                type="button"
                onClick={() => {
                  onSelectAgent(active ? null : ag);
                  setOpenFilter(null);
                }}
                className="inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] cursor-pointer"
                style={{
                  background: active ? "var(--hud-segment-selected)" : "var(--hud-surface-muted)",
                  color: active ? "var(--hud-text)" : "var(--hud-text-secondary)",
                }}
              >
                <AgentIcon agent={ag as AgentKind} size={12} light={light} />
                <span>{getAgentMeta(ag).label}</span>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}

export function UsageBucketTooltip({
  bucket,
  label,
  alignRight,
}: {
  bucket: StatisticsBucket;
  label: string;
  alignRight: boolean;
}) {
  const entries = Object.entries(bucket.by_agent)
    .sort((a, b) => b[1] - a[1])
    .slice(0, 5);

  return (
    <div
      className="pointer-events-none absolute top-2 z-30 w-56 rounded-lg border p-2.5 shadow-xl"
      style={{
        left: alignRight ? undefined : "12px",
        right: alignRight ? "12px" : undefined,
        backgroundColor: "var(--hud-popover)",
        borderColor: "var(--hud-border)",
        color: "var(--hud-text)",
      }}
    >
      <div className="text-[10.5px]" style={{ color: "var(--hud-text-muted)" }}>
        {label}
      </div>
      <div className="mt-0.5 flex items-baseline justify-between gap-2 hud-tabular">
        <strong className="text-[13.5px] font-semibold">
          {compactTokens(bucket.selected_tokens)} tokens
        </strong>
        {bucket.cost_usd > 0 && (
          <span className="text-[11px]" style={{ color: "var(--hud-text-secondary)" }}>
            {fmtMoney(bucket.cost_usd, "USD")}
          </span>
        )}
      </div>
      {entries.length > 0 && (
        <div
          className="mt-1.5 space-y-1 border-t pt-1.5 text-[11px]"
          style={{ borderColor: "var(--hud-border-subtle)" }}
        >
          {entries.map(([ag, tok]) => {
            const pct =
              bucket.selected_tokens > 0
                ? Math.round((tok / bucket.selected_tokens) * 100)
                : 0;
            return (
              <div key={ag} className="flex items-center justify-between gap-2">
                <span className="flex items-center gap-1.5 truncate">
                  <span
                    className="h-2 w-2 shrink-0 rounded-full"
                    style={{ background: agentColor(ag) }}
                  />
                  <span className="truncate">{getAgentMeta(ag).label}</span>
                </span>
                <span
                  className="shrink-0 hud-tabular"
                  style={{ color: "var(--hud-text-secondary)" }}
                >
                  {compactTokens(tok)} · {pct}%
                </span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
