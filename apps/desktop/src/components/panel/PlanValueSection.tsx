import { useMemo } from "react";
import { useI18n } from "../../i18n";
import type { AgentKind, HudSnapshot, PlanValue } from "../../types";
import { AgentIcon, accountProviderLabel } from "../AgentBadge";
import {
  DENSITY_METRICS,
  formatMoney,
  getPanelPalette,
  panelCardStyle,
  type DensitySpec,
} from "./panelTheme";

interface PlanItem {
  id: string;
  agent: AgentKind;
  provider: string;
  accountLabel: string | null;
  value: PlanValue;
}

function formatRatio(pv: PlanValue): string {
  const num =
    pv.value_multiple < 10
      ? pv.value_multiple.toFixed(1)
      : String(Math.round(pv.value_multiple));
  return `${pv.partial ? "≥" : ""}${num}×`;
}

/**
 * Compact subscription ROI card for the `planValue` panel section,
 * comparing 30-day API list value against monthly subscription cost.
 */
export function PlanValueSection({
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

  const plans = useMemo<PlanItem[]>(() => {
    const out: PlanItem[] = [];
    const analytics = snapshot.account_analytics?.accounts ?? {};
    for (const acc of snapshot.accounts ?? []) {
      if (focusAgent && acc.agent !== focusAgent) continue;
      if (agentFilter && agentFilter.length > 0 && !agentFilter.includes(acc.agent)) {
        continue;
      }
      const pv = analytics[acc.id]?.plan_value;
      if (!pv) continue;
      out.push({
        id: acc.id,
        agent: acc.agent,
        provider: accountProviderLabel(acc.agent, acc.provider),
        accountLabel: acc.account_label,
        value: pv,
      });
    }
    return out;
  }, [snapshot.accounts, snapshot.account_analytics, focusAgent, agentFilter]);

  return (
    <section
      data-hud-section="planValue"
      className="flex flex-col"
      style={{
        ...panelCardStyle(colors, density),
        gap: 6,
      }}
    >
      <div className="flex items-baseline justify-between gap-2">
        <strong className="text-[12.5px] font-semibold" style={{ color: colors.text }}>
          {t("hud.section_plan_value")}
        </strong>
        <span className="text-[10.5px]" style={{ color: colors.tertiary }}>
          {t("stats.kpi_api_value")}
        </span>
      </div>

      {plans.length === 0 ? (
        <span className="text-[11px]" style={{ color: colors.tertiary }}>
          {t("ledger.no_data")}
        </span>
      ) : (
        <div className="flex flex-col gap-2">
          {plans.map((item) => {
            const pv = item.value;
            const roiGood = pv.value_multiple >= 1;
            return (
              <div key={item.id} className="flex flex-col gap-0.5">
                <div className="flex min-w-0 items-center gap-1.5 text-[12px]">
                  <AgentIcon agent={item.agent} size={13} light={light} />
                  <strong className="truncate font-semibold" style={{ color: colors.text }}>
                    {item.provider} · {pv.tier}
                  </strong>
                  {item.accountLabel && (
                    <span
                      className="min-w-0 truncate text-[11px]"
                      style={{ color: colors.tertiary }}
                    >
                      {item.accountLabel}
                    </span>
                  )}
                  <span className="flex-1" />
                  <span
                    className="hud-tabular shrink-0 font-semibold"
                    style={{ color: roiGood ? colors.okText : colors.secondary }}
                    title={t("quota.plan_value_help")}
                  >
                    {formatRatio(pv)}
                  </span>
                </div>
                <div
                  className="hud-tabular truncate text-[11px]"
                  style={{ color: colors.secondary }}
                >
                  {t("quota.roi_detail", {
                    value: formatMoney(pv.api_value_usd, "USD"),
                    price: formatMoney(pv.monthly_usd, "USD"),
                    multiple: pv.value_multiple.toFixed(1),
                  })}
                </div>
                {pv.advice && (
                  <div
                    className="truncate text-[10.5px]"
                    style={{ color: colors.accent }}
                  >
                    {t(pv.advice.upgrade ? "quota.upgrade" : "quota.downgrade", {
                      tier: pv.advice.tier,
                      price: formatMoney(pv.advice.monthly_usd, "USD"),
                    })}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
