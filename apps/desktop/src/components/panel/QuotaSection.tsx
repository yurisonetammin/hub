import { memo, useMemo, useState } from "react";
import { useI18n } from "../../i18n";
import type {
  AccountDetail,
  AccountQuotaView,
  AgentKind,
  QuotaDisplay,
  ServiceIncident,
  UsageBreakdownItem,
} from "../../types";
import { AgentIcon, accountProviderLabel } from "../AgentBadge";
import { formatCompactTokens } from "../usage-meter";
import { AccountSection } from "./AccountSection";
import { MetricPicker } from "./MetricPicker";
import { ProviderQuickActions } from "./ProviderQuickActions";
import {
  DENSITY_METRICS,
  getPanelPalette,
  panelCardStyle,
  type DensitySpec,
  type PanelMeasure,
} from "./panelTheme";
import { computeProviderAvailability } from "./quotaMetrics";

export interface ProviderBlockProps {
  agent: AgentKind;
  providerName: string;
  accounts: AccountQuotaView[];
  analyticsByAccount: Record<string, AccountDetail | undefined>;
  incident?: ServiceIncident;
  agentUsage?: UsageBreakdownItem;
  quotaDisplay: QuotaDisplay;
  shortestWindowFirst: boolean;
  warnPct: number;
  dangerPct: number;
  showReset: boolean;
  now: number;
  light: boolean;
  density?: DensitySpec;
  onStats?: () => void;
}

/**
 * One sleek rounded provider card matching Agent HUD 0.7.1:
 * header (`AgentIcon` + provider name + 5-button `MetricPicker` for quota providers),
 * account subheaders, quota rows + optional reset credits, and/or API balance rows.
 * DeepSeek stays prepaid balance-only without 5-button quota metrics.
 */
export const SourceProviderBlock = memo(function SourceProviderBlock({
  agent,
  providerName,
  accounts,
  analyticsByAccount,
  incident,
  agentUsage,
  quotaDisplay,
  shortestWindowFirst,
  warnPct,
  dangerPct,
  showReset,
  now,
  light,
  density = DENSITY_METRICS.normal,
  onStats,
}: ProviderBlockProps) {
  const { t } = useI18n();
  const colors = getPanelPalette(light);
  const [measure, setMeasure] = useState<PanelMeasure>("quota");

  const isDeepSeek = agent === "deepseek";
  const hasQuotaMetrics = useMemo(
    () => !isDeepSeek && accounts.some((acc) => acc.windows.length > 0),
    [isDeepSeek, accounts],
  );

  const availability = useMemo(
    () =>
      computeProviderAvailability({
        accounts,
        analyticsByAccount,
        quotaDisplay,
        now,
        t,
      }),
    [accounts, analyticsByAccount, quotaDisplay, now, t],
  );

  const activeMeasure: PanelMeasure =
    hasQuotaMetrics && availability[measure]?.selectable ? measure : "quota";

  const title = accountProviderLabel(agent, providerName);
  const incidentKey = incident ? `quota.service_${incident.status}` : null;

  return (
    <section
      data-hud-provider={agent}
      className="flex flex-col"
      style={{
        ...panelCardStyle(colors, density),
        gap: density.block,
      }}
    >
      {/* Card Header */}
      <div className="flex min-h-[20px] items-center gap-1.5">
        <span className="inline-flex w-5 shrink-0 justify-center">
          <AgentIcon agent={agent} size={14} light={light} />
        </span>
        <strong
          className="min-w-0 flex-1 truncate text-[13px] font-bold leading-4"
          style={{ color: colors.text }}
          title={title}
        >
          {title}
        </strong>
        <ProviderQuickActions label={title} onStats={onStats} />
        {hasQuotaMetrics && (
          <MetricPicker
            selected={activeMeasure}
            onSelect={setMeasure}
            light={light}
            availability={availability}
          />
        )}
      </div>

      {/* Service Incident Banner */}
      {incident && incidentKey && (
        <div
          className="rounded-md px-1.5 py-0.5 text-[11px] leading-snug"
          style={{ color: colors.warningText }}
        >
          {t(incidentKey)}
          {incident.incident ? ` · ${incident.incident}` : ""}
        </div>
      )}

      {/* Account sections */}
      {accounts.length > 0 ? (
        accounts.map((acc, accIndex) => (
          <AccountSection
            key={acc.id}
            account={acc}
            accountIndex={accIndex}
            detail={analyticsByAccount[acc.id]}
            agentUsage={agentUsage}
            isDeepSeek={isDeepSeek}
            measure={activeMeasure}
            quotaDisplay={quotaDisplay}
            shortestWindowFirst={shortestWindowFirst}
            warnPct={warnPct}
            dangerPct={dangerPct}
            showReset={showReset}
            now={now}
            light={light}
            density={density}
            onStats={onStats}
          />
        ))
      ) : (
        <div
          className="flex items-center justify-between gap-2 px-1.5 text-[11.5px]"
          style={{ color: colors.secondary }}
        >
          <span>{t("ledger.total_30d")}</span>
          <strong className="hud-tabular" style={{ color: colors.text }}>
            {agentUsage && agentUsage.total_tokens > 0
              ? `${formatCompactTokens(agentUsage.total_tokens)} tok`
              : "--"}
          </strong>
        </div>
      )}
    </section>
  );
});
