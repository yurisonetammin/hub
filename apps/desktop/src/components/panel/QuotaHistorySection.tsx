import { useMemo } from "react";
import { useI18n } from "../../i18n";
import { quotaUsedPct } from "../../quota";
import type { AgentKind, HudSnapshot } from "../../types";
import { AgentIcon, accountProviderLabel } from "../AgentBadge";
import {
  displayQuotaPct,
  levelFillColor,
  quotaLevelFromPct,
} from "../usage-meter";
import {
  DENSITY_METRICS,
  getPanelPalette,
  panelCardStyle,
  type DensitySpec,
} from "./panelTheme";

/**
 * Compact cycle-lane visualization for the `quotaHistory` panel section,
 * rendering recent quota samples per provider window from `account_analytics`.
 */
export function QuotaHistorySection({
  snapshot,
  focusAgent,
  agentFilter,
  light,
  density = DENSITY_METRICS.normal,
}: {
  snapshot: HudSnapshot;
  focusAgent?: AgentKind | null;
  agentFilter?: AgentKind[];
  light: boolean;
  density?: DensitySpec;
}) {
  const { t } = useI18n();
  const colors = getPanelPalette(light);
  const warnPct = snapshot.config.glow_warn_pct ?? 70;
  const dangerPct = snapshot.config.glow_danger_pct ?? 90;
  const display = snapshot.config.quota_display ?? "used";

  const rows = useMemo(() => {
    const out: Array<{
      key: string;
      agent: AgentKind;
      provider: string;
      windowLabel: string;
      currentUsed: number | null;
      samples: number[];
    }> = [];
    for (const acc of snapshot.accounts ?? []) {
      if (focusAgent && acc.agent !== focusAgent) continue;
      if (agentFilter && agentFilter.length > 0 && !agentFilter.includes(acc.agent)) {
        continue;
      }
      const detail = snapshot.account_analytics?.accounts[acc.id];
      acc.windows.forEach((w, idx) => {
        const hist = detail?.windows[idx]?.history ?? [];
        const currentUsed = quotaUsedPct(w);
        const samples =
          hist.length > 0
            ? hist.slice(-16).map((h) => Math.max(0, Math.min(100, h.used_pct)))
            : currentUsed != null
              ? [currentUsed]
              : [];
        if (samples.length === 0) return;
        out.push({
          key: `${acc.id}:${w.label}`,
          agent: acc.agent,
          provider: accountProviderLabel(acc.agent, acc.provider),
          windowLabel: w.label,
          currentUsed,
          samples,
        });
      });
    }
    return out.slice(0, 8);
  }, [snapshot.accounts, snapshot.account_analytics, focusAgent, agentFilter]);

  return (
    <section
      data-hud-section="quotaHistory"
      className="flex flex-col"
      style={{
        ...panelCardStyle(colors, density),
        gap: 6,
      }}
    >
      <div className="flex items-center justify-between gap-2">
        <strong className="text-[12.5px] font-semibold" style={{ color: colors.text }}>
          {t("hud.section_quota_history")}
        </strong>
        <span className="text-[10.5px]" style={{ color: colors.tertiary }}>
          {t("ledger.quota_history")}
        </span>
      </div>

      {rows.length === 0 ? (
        <span className="text-[11px]" style={{ color: colors.tertiary }}>
          {t("ledger.no_data")}
        </span>
      ) : (
        <div className="flex flex-col gap-1.5">
          {rows.map((row) => {
            const shown = displayQuotaPct(row.currentUsed, display);
            const lvl = quotaLevelFromPct(row.currentUsed, warnPct, dangerPct);
            return (
              <div
                key={row.key}
                className="grid items-end gap-2"
                style={{ gridTemplateColumns: "112px minmax(0, 1fr)" }}
              >
                <div className="flex min-w-0 items-center gap-1.5 text-[11px]">
                  <AgentIcon agent={row.agent} size={11} light={light} />
                  <span
                    className="min-w-0 flex-1 truncate"
                    style={{ color: colors.secondary }}
                    title={`${row.provider} · ${row.windowLabel}`}
                  >
                    {row.windowLabel}
                  </span>
                  <span
                    className="hud-tabular shrink-0 font-medium"
                    style={{
                      color:
                        lvl === "warning" || lvl === "critical"
                          ? levelFillColor(lvl, light)
                          : colors.text,
                    }}
                  >
                    {shown != null ? `${Math.round(shown)}%` : "—"}
                  </span>
                </div>
                <div
                  className="flex h-[18px] items-end gap-[2px]"
                  style={{ boxShadow: `inset 0 -1px 0 ${colors.divider}` }}
                >
                  {row.samples.map((pct, i) => {
                    const barLvl = quotaLevelFromPct(pct, warnPct, dangerPct);
                    const color =
                      barLvl === "normal"
                        ? colors.secondary
                        : levelFillColor(barLvl, light);
                    const isLast = i === row.samples.length - 1;
                    return (
                      <span
                        key={i}
                        title={`${Math.round(pct)}%`}
                        className="min-w-[3px] flex-1 rounded-t-[1.5px]"
                        style={{
                          height: `${Math.max(10, pct)}%`,
                          background: color,
                          opacity: isLast ? 0.95 : 0.55,
                        }}
                      />
                    );
                  })}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
