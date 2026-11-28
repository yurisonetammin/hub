import { useState } from "react";
import { Download, Play, Trash2 } from "lucide-react";
import { api } from "../api";
import { useI18n } from "../i18n";
import type {
  AccountAnalytics,
  AccountQuotaView,
  DailyUsageBucket,
  RelaySettings,
  SessionView,
  UsageBreakdownItem,
  UsageSummary,
} from "../types";
import { AccountQuotaSection } from "./AccountQuotaSection";
import { RelaySettingsSection } from "./RelaySettingsSection";
import { getAgentMeta } from "./AgentBadge";
import { HudPanel } from "./HudPanel";
import { AnalyticsSection } from "./ledger/AnalyticsSection";
import { HeatmapSection } from "./ledger/HeatmapSection";
import { PricingSettings } from "./ledger/PricingSettings";
import { SessionsSection } from "./ledger/SessionsSection";

interface Props {
  sessions: SessionView[];
  usage: UsageSummary;
  accounts: AccountQuotaView[];
  analytics?: AccountAnalytics;
  relaySettings?: Record<string, RelaySettings>;
  warnPct: number;
  dangerPct: number;
  onToast: (msg: string) => void;
}

type BreakdownTab = "agent" | "model" | "project";

function fmtTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return `${n}`;
}

export function LedgerPanel({
  sessions,
  usage,
  accounts,
  analytics,
  relaySettings,
  warnPct,
  dangerPct,
  onToast,
}: Props) {
  const { t } = useI18n();
  const [groupBy, setGroupBy] = useState<BreakdownTab>("agent");
  const [hoverDay, setHoverDay] = useState<DailyUsageBucket | null>(null);
  const [editingBudget, setEditingBudget] = useState(false);
  const [budgetInput, setBudgetInput] = useState(String(usage.daily_budget_usd));

  const pct = Math.min(100, Math.max(0, usage.budget_ratio * 100));
  const barColor =
    pct >= dangerPct
      ? "bg-rose-500"
      : pct >= warnPct
      ? "bg-amber-400"
      : "bg-emerald-400";

  const maxDailyCost = Math.max(0.001, ...usage.daily.map((d) => d.cost_usd));
  const maxDailyTokens = Math.max(1, ...usage.daily.map((d) => d.total_tokens));

  const breakdownList: UsageBreakdownItem[] =
    groupBy === "agent"
      ? usage.by_agent
      : groupBy === "model"
      ? usage.by_model
      : usage.by_project;
  const maxBreakCost = Math.max(0.0001, ...breakdownList.map((i) => i.cost_usd));

  const saveBudget = async () => {
    const parsed = Number.parseFloat(budgetInput);
    if (!Number.isNaN(parsed) && parsed > 0) {
      await api.updateHudSettings({ daily_budget_usd: parsed });
      onToast(t("ledger.toast_budget", { amount: parsed.toFixed(2) }));
    }
    setEditingBudget(false);
  };

  const handleExport = async () => {
    try {
      const path = await api.exportLedgerCsv();
      onToast(t("ledger.toast_exported", { path }));
    } catch (e) {
      onToast(t("ledger.toast_export_fail", { err: String(e) }));
    }
  };

  return (
    <div className="space-y-3">
      <HudPanel panel="ledger" sessions={sessions} accounts={accounts} usage={usage} slots={{
      summary: <div className="grid grid-cols-3 gap-2">
        <div className="rounded-xl border border-slate-800 bg-slate-900/75 p-2.5">
          <div className="text-[10px] text-slate-400">{t("ledger.today_spend")}</div>
          <div className="mt-1 tabular-nums text-sm font-bold text-slate-100">
            ${usage.today_cost_usd.toFixed(2)}
          </div>
          <div className="tabular-nums text-[10.5px] text-sky-300">
            {fmtTokens(usage.today_tokens)} tok
          </div>
        </div>
        <div className="rounded-xl border border-slate-800 bg-slate-900/75 p-2.5">
          <div className="text-[10px] text-slate-400">{t("ledger.window_5h")}</div>
          <div className="mt-1 tabular-nums text-sm font-bold text-slate-100">
            ${usage.last_5h_cost_usd.toFixed(2)}
          </div>
          <div className="tabular-nums text-[10.5px] text-violet-300">
            {fmtTokens(usage.last_5h_tokens)} tok
          </div>
        </div>
        <div className="rounded-xl border border-slate-800 bg-slate-900/75 p-2.5">
          <div className="text-[10px] text-slate-400">{t("ledger.total_30d")}</div>
          <div className="mt-1 tabular-nums text-sm font-bold text-slate-100">
            ${usage.last_30d_cost_usd.toFixed(2)}
          </div>
          <div className="tabular-nums text-[10.5px] text-emerald-300">
            {fmtTokens(usage.last_30d_tokens)} tok
          </div>
        </div>
      </div>,
      accounts: <AccountQuotaSection accounts={accounts.filter((a) => !a.id.startsWith("relay:"))} analytics={analytics} onToast={onToast} />,
      relays: <RelaySettingsSection relays={analytics?.relays ?? []} settings={relaySettings ?? {}} accounts={accounts} onToast={onToast} />,
      budget: <section className="rounded-xl border border-slate-800 bg-slate-900/75 p-3 space-y-2">
        <div className="flex items-center justify-between text-[11px]">
          <span className="font-semibold text-slate-200">
            {t("ledger.budget_gauge", { pct: pct.toFixed(0) })}
          </span>
          {editingBudget ? (
            <div className="flex items-center gap-1">
              <input
                type="number"
                step="0.5"
                min="0.5"
                value={budgetInput}
                onChange={(e) => setBudgetInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void saveBudget();
                  if (e.key === "Escape") setEditingBudget(false);
                }}
                className="w-16 rounded border border-slate-700 bg-slate-950 px-1.5 py-0.5 text-[11px] text-slate-100"
              />
              <button
                type="button"
                onClick={() => void saveBudget()}
                className="rounded bg-sky-500 px-1.5 py-0.5 text-[10px] font-semibold text-slate-950 cursor-pointer"
              >
                {t("ledger.save")}
              </button>
            </div>
          ) : (
            <button
              type="button"
              onClick={() => {
                setBudgetInput(String(usage.daily_budget_usd));
                setEditingBudget(true);
              }}
              className="tabular-nums text-slate-400 hover:text-sky-300 cursor-pointer"
            >
              {t("ledger.budget_edit", { amount: usage.daily_budget_usd.toFixed(2) })}
            </button>
          )}
        </div>
        <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-800">
          <div
            className={`h-full rounded-full transition-all duration-300 ${barColor}`}
            style={{ width: `${pct}%` }}
          />
        </div>
      </section>,
      trend: <section className="rounded-xl border border-slate-800 bg-slate-900/75 p-3 space-y-2">
        <div className="flex items-center justify-between text-[11px]">
          <span className="font-semibold text-slate-200">{t("ledger.trend_30d")}</span>
          <span className="tabular-nums text-[10.5px] text-slate-400">
            {hoverDay
              ? `${hoverDay.date}: ${fmtTokens(hoverDay.total_tokens)} tok · $${hoverDay.cost_usd.toFixed(3)}`
              : t("ledger.hover_hint")}
          </span>
        </div>

        <svg
          viewBox="0 0 360 76"
          className="w-full h-20 overflow-visible"
          onMouseLeave={() => setHoverDay(null)}
        >
          {usage.daily.map((day, idx) => {
            const w = 8;
            const gap = 4;
            const x = idx * (w + gap);
            const ratio =
              usage.last_30d_cost_usd > 0
                ? day.cost_usd / maxDailyCost
                : day.total_tokens / maxDailyTokens;
            const barH = Math.max(day.total_tokens > 0 ? 4 : 2, ratio * 64);
            const y = 72 - barH;
            const isHovered = hoverDay?.date === day.date;
            return (
              <rect
                key={day.date}
                x={x}
                y={y}
                width={w}
                height={barH}
                rx={2}
                onMouseEnter={() => setHoverDay(day)}
                fill={
                  day.total_tokens === 0
                    ? "#1e293b"
                    : isHovered
                    ? "#7dd3fc"
                    : "#38bdf8"
                }
                opacity={day.total_tokens === 0 ? 0.65 : isHovered ? 1 : 0.85}
              />
            );
          })}
        </svg>
      </section>,
      breakdown: <section className="rounded-xl border border-slate-800 bg-slate-900/75 p-3 space-y-2">
        <div className="flex items-center justify-between">
          <span className="text-xs font-semibold text-slate-100">{t("ledger.breakdown")}</span>
          <div className="flex items-center gap-1">
            {(
              [
                ["agent", t("ledger.by_agent")],
                ["model", t("ledger.by_model")],
                ["project", t("ledger.by_project")],
              ] as const
            ).map(([k, label]) => (
              <button
                key={k}
                type="button"
                onClick={() => setGroupBy(k)}
                className={`rounded-md px-2 py-0.5 text-[10.5px] cursor-pointer ${
                  groupBy === k
                    ? "bg-sky-500/20 text-sky-200 ring-1 ring-sky-400/35"
                    : "bg-slate-800 text-slate-400 hover:text-slate-200"
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {breakdownList.length > 0 ? (
          <div className="space-y-1.5">
            {breakdownList.slice(0, 10).map((item) => {
              const widthPct = Math.max(6, (item.cost_usd / maxBreakCost) * 100);
              const displayKey =
                groupBy === "agent" ? getAgentMeta(item.key).label : item.key;
              return (
                <div key={item.key} className="space-y-0.5 text-[11px]">
                  <div className="flex items-center justify-between gap-2">
                    <span className="truncate text-slate-200 font-medium">
                      {displayKey}
                    </span>
                    <span className="tabular-nums text-slate-300 shrink-0">
                      {fmtTokens(item.total_tokens)} · ${item.cost_usd.toFixed(3)}
                    </span>
                  </div>
                  <div className="h-1 w-full rounded-full bg-slate-800 overflow-hidden">
                    <div
                      className="h-full rounded-full bg-sky-400/80"
                      style={{ width: `${widthPct}%` }}
                    />
                  </div>
                </div>
              );
            })}
          </div>
        ) : (
          <div className="py-3 text-center text-[11px] text-slate-500">
            {t("ledger.empty")}
          </div>
        )}
      </section>,
      }} />

      <AnalyticsSection />
      <SessionsSection />
      <HeatmapSection />
      <PricingSettings onToast={onToast} />

      {/* Actions */}
      <div className="flex items-center justify-between gap-2">
        <button
          type="button"
          onClick={() => void api.simulateUsageRecord("claude_code")}
          className="inline-flex items-center gap-1 rounded-lg border border-slate-700 bg-slate-800 hover:bg-slate-700 px-2.5 py-1.5 text-[11px] text-slate-200 cursor-pointer"
        >
          <Play className="h-3 w-3 text-sky-300" />
          {t("ledger.sim_record")}
        </button>
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => void handleExport()}
            className="inline-flex items-center gap-1 rounded-lg border border-slate-700 bg-slate-800 hover:bg-slate-700 px-2.5 py-1.5 text-[11px] text-slate-200 cursor-pointer"
          >
            <Download className="h-3 w-3" />
            {t("ledger.export_csv")}
          </button>
          <button
            type="button"
            onClick={() => {
              void api.clearLedger();
              onToast(t("ledger.toast_cleared"));
            }}
            className="inline-flex items-center gap-1 rounded-lg border border-rose-500/35 bg-rose-500/15 hover:bg-rose-500/25 px-2.5 py-1.5 text-[11px] text-rose-200 cursor-pointer"
          >
            <Trash2 className="h-3 w-3" />
            {t("ledger.clear")}
          </button>
        </div>
      </div>
    </div>
  );
}
