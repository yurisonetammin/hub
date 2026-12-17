import { useMemo } from "react";
import { useI18n } from "../../i18n";
import type { AccountQuotaView, AgentKind, HudSnapshot } from "../../types";
import { getAgentMeta } from "../AgentBadge";
import {
  DENSITY_METRICS,
  getPanelPalette,
  orderByList,
  panelCardStyle,
  type DensitySpec,
} from "./panelTheme";
import { SourceProviderBlock } from "./QuotaSection";
import { suppressSharedQuotas } from "./sharedQuota";

interface ProviderGroup {
  key: string;
  agent: AgentKind;
  providerName: string;
  accounts: AccountQuotaView[];
}

export function QuotaBlocks({
  snapshot,
  focusAgent,
  agentFilter,
  light,
  density = DENSITY_METRICS.normal,
  now,
  onStats,
}: {
  snapshot: HudSnapshot;
  focusAgent?: AgentKind | null;
  agentFilter?: AgentKind[];
  light: boolean;
  density?: DensitySpec;
  now: number;
  onStats?: () => void;
}) {
  const { t } = useI18n();
  const colors = getPanelPalette(light);
  const cfg = snapshot.config;

  const groups = useMemo<ProviderGroup[]>(() => {
    const byKey = new Map<string, ProviderGroup>();
    const live = snapshot.active_agents;
    const isOpen = (agent: AgentKind) =>
      !live || live.some((row) => row.agent === agent && row.confirmed !== false && row.instance_count > 0);
    const allow = (agent: AgentKind) => {
      if (!isOpen(agent)) return false;
      if (focusAgent && agent !== focusAgent) return false;
      if (agentFilter && agentFilter.length > 0 && !agentFilter.includes(agent)) {
        return false;
      }
      return true;
    };

    for (const acc of suppressSharedQuotas((snapshot.accounts ?? []).filter((account) => allow(account.agent)))) {
      if (
        acc.status === "unavailable" &&
        acc.windows.length === 0 &&
        acc.balance == null &&
        !focusAgent
      ) {
        continue;
      }
      const key = acc.id.startsWith("relay:") ? `relay:${acc.provider}` : acc.agent;
      const existing = byKey.get(key);
      if (existing) {
        existing.accounts.push(acc);
      } else {
        byKey.set(key, {
          key: acc.agent,
          agent: acc.agent,
          providerName: acc.provider || getAgentMeta(acc.agent).label,
          accounts: [acc],
        });
      }
    }

    // If a focused agent or active session has no account row yet, still show a compact card.
    if (focusAgent && isOpen(focusAgent) && !byKey.has(focusAgent)) {
      byKey.set(focusAgent, {
        key: focusAgent,
        agent: focusAgent,
        providerName: getAgentMeta(focusAgent).label,
        accounts: [],
      });
    } else if (byKey.size === 0) {
      for (const sess of snapshot.sessions ?? []) {
        if (!allow(sess.agent) || byKey.has(sess.agent)) continue;
        byKey.set(sess.agent, {
          key: sess.agent,
          agent: sess.agent,
          providerName: getAgentMeta(sess.agent).label,
          accounts: [],
        });
      }
    }

    return orderByList(Array.from(byKey.values()), cfg.agent_order ?? []);
  }, [snapshot.accounts, snapshot.sessions, snapshot.active_agents, focusAgent, agentFilter, cfg.agent_order]);

  const usageByAgent = useMemo(() => {
    const map = new Map(snapshot.usage.by_agent.map((item) => [item.key, item]));
    return map;
  }, [snapshot.usage.by_agent]);

  if (groups.length === 0) {
    return (
      <div
        className="text-center text-[11.5px] leading-relaxed"
        style={{
          ...panelCardStyle(colors, density),
          color: colors.secondary,
        }}
      >
        {t("quota.empty")}
      </div>
    );
  }

  return (
    <div
      data-hud-widget="quota"
      className="flex flex-col"
      style={{ gap: density.section }}
    >
      {groups.map((group) => (
        <SourceProviderBlock
          key={`${group.key}:${group.providerName}`}
          agent={group.agent}
          providerName={group.providerName}
          accounts={group.accounts}
          analyticsByAccount={snapshot.account_analytics?.accounts ?? {}}
          incident={snapshot.account_analytics?.incidents[group.providerName]}
          agentUsage={usageByAgent.get(group.agent)}
          quotaDisplay={cfg.quota_display ?? "used"}
          shortestWindowFirst={Boolean(cfg.shortest_window_first)}
          warnPct={cfg.glow_warn_pct ?? 70}
          dangerPct={cfg.glow_danger_pct ?? 90}
          showReset={cfg.panel_show_reset ?? true}
          now={now}
          light={light}
          density={density}
          onStats={onStats}
        />
      ))}
    </div>
  );
}
