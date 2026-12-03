import { AgentIcon, getAgentMeta } from "../AgentBadge";
import { useI18n } from "../../i18n";
import type { AgentKind, AgentUsageDetail } from "../../types";
import { MiniBarSparkline } from "./Sparkline";
import { agentColor, compactTokens, fmtDualCost, modelColor } from "./statsHelpers";

export function AgentDetailCard({
  detail,
  totalTokens,
  excludeCacheRead,
  light,
}: {
  detail: AgentUsageDetail;
  totalTokens: number;
  excludeCacheRead: boolean;
  light: boolean;
}) {
  const { t } = useI18n();
  const meta = getAgentMeta(detail.agent);
  const accent = agentColor(detail.agent);
  const sharePct = Math.round((detail.selected_tokens / totalTokens) * 100);
  const topModels = detail.models.slice(0, 3);
  const modelDenom = Math.max(
    1,
    detail.models.reduce(
      (sum, m) =>
        sum +
        (excludeCacheRead
          ? Math.max(0, m.total_tokens - m.tokens.cache_read)
          : m.total_tokens),
      0,
    ),
  );

  return (
    <article className="hud-settings-card flex flex-col gap-3 px-4 py-3.5 min-w-0">
      {/* Card Header */}
      <div className="flex items-center gap-2 min-w-0">
        <span
          className="inline-flex h-[26px] w-[26px] shrink-0 items-center justify-center rounded-[6px]"
          style={{ background: `${accent}26` }}
        >
          <AgentIcon agent={detail.agent as AgentKind} size={14} light={light} />
        </span>
        <strong className="truncate text-[13px] font-semibold">{meta.label}</strong>
        <span
          className="ml-auto shrink-0 rounded-full px-2 py-0.5 text-[11px] hud-tabular"
          style={{
            background: "var(--hud-meter-track)",
            color: "var(--hud-text-secondary)",
          }}
        >
          {sharePct}%
        </span>
      </div>

      {/* Main Token Figure + Mini Vertical Bar Sparkline */}
      <div className="flex items-end justify-between gap-3">
        <div className="shrink-0">
          <div className="text-[24px] font-semibold leading-tight tracking-tight hud-tabular">
            {compactTokens(detail.selected_tokens)}
          </div>
          <div className="mt-0.5 text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
            {excludeCacheRead
              ? t("stats.exclude_cache_read")
              : t("stats.include_cache_read")}
          </div>
        </div>
        <div className="w-28 max-w-[46%] flex-1">
          <MiniBarSparkline values={detail.series} color={accent} height={28} />
        </div>
      </div>

      {/* 2x2 Breakdown Footer (Input / Output / Reasoning / Cache Write) */}
      <div className="grid grid-cols-2 gap-x-4 gap-y-1.5 text-[11.5px]">
        <BreakdownCell label={t("stats.tok_input")} value={compactTokens(detail.tokens.input)} />
        <BreakdownCell label={t("stats.tok_output")} value={compactTokens(detail.tokens.output)} />
        <BreakdownCell
          label={t("stats.tok_reasoning")}
          value={compactTokens(detail.tokens.reasoning)}
        />
        <BreakdownCell
          label={t("stats.tok_cache_write")}
          value={compactTokens(detail.tokens.cache_write)}
        />
      </div>

      {/* Cost & Cache Read subtle row */}
      <div
        className="flex items-center justify-between gap-2 border-t pt-2 text-[11px] hud-tabular"
        style={{
          borderColor: "var(--hud-border-subtle)",
          color: "var(--hud-text-muted)",
        }}
      >
        <span>
          {t("ledger.tok_cache_read")} {compactTokens(detail.tokens.cache_read)}
        </span>
        <span className="font-medium" style={{ color: "var(--hud-text-secondary)" }}>
          {fmtDualCost(detail.cost_usd, detail.cost_cny)} · {detail.session_count}{" "}
          {t("stats.kpi_sessions")}
        </span>
      </div>

      {/* Top Models Share Bar + List */}
      {topModels.length > 0 && (
        <div className="grid gap-1.5 pt-0.5">
          <div
            className="flex h-[5px] w-full overflow-hidden rounded-full"
            style={{ background: "var(--hud-meter-track)" }}
          >
            {detail.models.map((m) => {
              const mv = excludeCacheRead
                ? Math.max(0, m.total_tokens - m.tokens.cache_read)
                : m.total_tokens;
              const pct = (mv / modelDenom) * 100;
              if (pct <= 0) return null;
              return (
                <span
                  key={m.model}
                  style={{ width: `${pct}%`, background: modelColor(m.model) }}
                />
              );
            })}
          </div>
          {topModels.map((m) => {
            const mv = excludeCacheRead
              ? Math.max(0, m.total_tokens - m.tokens.cache_read)
              : m.total_tokens;
            const mpct = Math.round((mv / modelDenom) * 100);
            return (
              <div
                key={m.model}
                className="flex items-center gap-1.5 text-[11px] min-w-0"
              >
                <span
                  className="h-2 w-2 shrink-0 rounded-full"
                  style={{ background: modelColor(m.model) }}
                />
                <span className="truncate flex-1" title={m.model}>
                  {m.model}
                </span>
                <span className="shrink-0 hud-tabular font-medium">
                  {compactTokens(mv)}
                </span>
                <span
                  className="w-8 shrink-0 text-right hud-tabular"
                  style={{ color: "var(--hud-text-muted)" }}
                >
                  {mpct}%
                </span>
              </div>
            );
          })}
        </div>
      )}
    </article>
  );
}

function BreakdownCell({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-2 min-w-0">
      <span className="truncate" style={{ color: "var(--hud-text-muted)" }}>
        {label}
      </span>
      <strong className="shrink-0 font-semibold hud-tabular">{value}</strong>
    </div>
  );
}
