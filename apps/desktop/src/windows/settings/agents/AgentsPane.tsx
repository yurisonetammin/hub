import { useMemo, useState } from "react";
import { ChevronRight, RefreshCw, Search } from "lucide-react";
import { AgentIcon } from "../../../components/AgentBadge";
import { MessagingSettings } from "../../../components/MessagingSettings";
import { useI18n } from "../../../i18n";
import type { HudSnapshotEx } from "../../../screenTypes";
import type { AgentKind, HookConfigStatus } from "../../../types";
import {
  CollapsibleCard,
  SettingsSection,
  SettingsStatusPill,
  pickText,
} from "../settingsShared";
import { AgentDetailPane } from "./AgentDetailPane";
import {
  buildAgentModels,
  groupAgentModels,
  type AgentListSection,
  type AgentRowModel,
} from "./agentGroups";

interface Props {
  snapshot: HudSnapshotEx;
  hookConfigs: HookConfigStatus[];
  onRefreshDiagnostics: () => Promise<void>;
  onToast: (msg: string) => void;
}

export function AgentsPane({
  snapshot,
  hookConfigs,
  onRefreshDiagnostics,
  onToast,
}: Props) {
  const { t, resolvedLang } = useI18n();
  const [selectedAgent, setSelectedAgent] = useState<AgentKind | null>(null);
  const [query, setQuery] = useState("");

  const models = useMemo(
    () => buildAgentModels(snapshot, hookConfigs),
    [snapshot, hookConfigs],
  );

  const normalizedQuery = query.trim().toLowerCase();

  const { detectedSections, otherSections, otherCount } = useMemo(() => {
    const matches = (m: AgentRowModel) => {
      if (!normalizedQuery) return true;
      return (
        m.label.toLowerCase().includes(normalizedQuery) ||
        m.agent.toLowerCase().includes(normalizedQuery) ||
        m.accounts.some((a) =>
          (a.account_label ?? "").toLowerCase().includes(normalizedQuery),
        )
      );
    };

    const filtered = models.filter(matches);
    if (normalizedQuery) {
      return {
        detectedSections: groupAgentModels(filtered, resolvedLang),
        otherSections: [] as AgentListSection[],
        otherCount: 0,
      };
    }

    const found = filtered.filter((m) => m.detected);
    const missing = filtered.filter((m) => !m.detected);

    // On a fresh install where nothing is detected yet, surface the core popular
    // agents in the primary list so Screenshot 3's layout still shines.
    const primary = found.length > 0 ? found : filtered.slice(0, 12);
    const secondary = found.length > 0 ? missing : filtered.slice(12);

    return {
      detectedSections: groupAgentModels(primary, resolvedLang),
      otherSections: groupAgentModels(secondary, resolvedLang),
      otherCount: secondary.length,
    };
  }, [models, normalizedQuery, resolvedLang]);

  if (selectedAgent) {
    const hook = hookConfigs.find((c) => c.agent === selectedAgent);
    return (
      <AgentDetailPane
        agent={selectedAgent}
        snapshot={snapshot}
        hookConfig={hook}
        onBack={() => setSelectedAgent(null)}
        onRefreshDiagnostics={onRefreshDiagnostics}
        onToast={onToast}
      />
    );
  }

  const renderRow = (row: AgentRowModel, indented: boolean) => (
    <button
      key={row.agent}
      type="button"
      onClick={() => setSelectedAgent(row.agent)}
      className={`flex w-full min-h-[40px] items-center gap-2.5 py-2 pr-3 text-left text-[13px] transition hover:bg-black/[0.04] dark:hover:bg-white/[0.04] cursor-pointer ${
        indented ? "pl-7" : "pl-3.5"
      }`}
      style={{ color: "var(--hud-text)" }}
    >
      <AgentIcon agent={row.agent} size={18} />
      <span className="min-w-0 flex-1 truncate font-normal">{row.label}</span>
      <span className="flex shrink-0 items-center gap-1.5">
        {row.hasLiveStatus && (
          <SettingsStatusPill tone="neutral">
            {t("settings.badge_live_status")}
          </SettingsStatusPill>
        )}
        {row.hasAnswers && (
          <SettingsStatusPill tone="neutral">
            {t("settings.badge_answers")}
          </SettingsStatusPill>
        )}
        {row.hook?.stale_path && (
          <SettingsStatusPill tone="amber">
            {t("hooks.stale_path")}
          </SettingsStatusPill>
        )}
      </span>
      <ChevronRight
        className="h-3.5 w-3.5 shrink-0"
        style={{ color: "var(--hud-text-muted)" }}
      />
    </button>
  );

  const renderSections = (sections: AgentListSection[]) => (
    <div
      className="divide-y"
      style={{ borderColor: "var(--hud-border-subtle)" }}
    >
      {sections.map((section) => {
        if (!section.vendorName) {
          return (
            <div key={section.key}>
              {section.rows.map((r) => renderRow(r, false))}
            </div>
          );
        }
        return (
          <div
            key={section.key}
            role="group"
            aria-label={section.vendorName}
            className="py-1"
          >
            <button
              type="button"
              onClick={() => setSelectedAgent(section.rows[0].agent)}
              className="flex w-full items-center gap-1.5 px-3.5 pt-1.5 pb-1 text-left text-[11px] font-medium transition hover:opacity-90 cursor-pointer"
              style={{ color: "var(--hud-text-muted)" }}
            >
              <span>{section.vendorName}</span>
              <ChevronRight className="h-3 w-3 opacity-70" />
              {section.sharedEmails.length > 0 && (
                <span className="ml-auto inline-flex items-center gap-1.5 min-w-0">
                  <span className="truncate text-[11px]">
                    {section.sharedEmails[0]}
                  </span>
                  <SettingsStatusPill tone="neutral">
                    {t("settings.badge_merged")}
                  </SettingsStatusPill>
                </span>
              )}
            </button>
            {section.rows.map((r) => renderRow(r, true))}
          </div>
        );
      })}
    </div>
  );

  return (
    <div className="space-y-5">
      <SettingsSection
        title={pickText(resolvedLang, {
          zh: "智能体消息传递",
          en: "Agent messaging",
          ja: "エージェント間メッセージ",
        })}
      >
        <div className="p-3.5">
          <MessagingSettings onNotice={onToast} />
        </div>
      </SettingsSection>

      {/* Search + Refresh bar */}
      <div className="flex items-center gap-2">
        <div className="relative flex-1">
          <Search
            className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2"
            style={{ color: "var(--hud-text-muted)" }}
          />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("hooks.search_placeholder")}
            className="w-full rounded-[8px] border py-1.5 pl-8 pr-3 text-[12px] outline-none"
            style={{
              backgroundColor: "var(--hud-card)",
              borderColor: "var(--hud-card-border)",
              color: "var(--hud-text)",
            }}
          />
        </div>
        <button
          type="button"
          onClick={() => void onRefreshDiagnostics()}
          className="inline-flex shrink-0 items-center gap-1 rounded-[8px] border px-2.5 py-1.5 text-[11.5px] transition hover:opacity-90 cursor-pointer"
          style={{
            borderColor: "var(--hud-card-border)",
            backgroundColor: "var(--hud-card)",
            color: "var(--hud-text-secondary)",
          }}
        >
          <RefreshCw className="h-3.5 w-3.5" />
          {t("quota.refresh")}
        </button>
      </div>

      {/* Primary detected agents */}
      <SettingsSection
        title={pickText(resolvedLang, {
          zh: "你的智能体",
          en: "Your agents",
          ja: "利用中のエージェント",
        })}
      >
        {detectedSections.length === 0 ? (
          <div
            className="px-4 py-6 text-center text-[12px]"
            style={{ color: "var(--hud-text-muted)" }}
          >
            {t("hooks.no_match")}
          </div>
        ) : (
          renderSections(detectedSections)
        )}
      </SettingsSection>

      {/* Undetected / other agents folded in a collapsible card */}
      {otherCount > 0 && (
        <CollapsibleCard
          title={pickText(resolvedLang, {
            zh: "未在此电脑上检测到",
            en: "Not on this computer",
            ja: "このPCでは未検出",
          })}
          summary={otherCount}
        >
          {renderSections(otherSections)}
        </CollapsibleCard>
      )}
    </div>
  );
}
