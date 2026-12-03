import { Fragment, useEffect, useMemo, useState } from "react";
import { api } from "../../../api";
import type { ResolvedAppearance } from "../../../appearance";
import { AgentIcon, getAgentMeta } from "../../../components/AgentBadge";
import { PanelPartPreview } from "../../../components/panel/index";
import { collectRestingAgents } from "../../../components/usage-meter/index";
import { useI18n } from "../../../i18n";
import type { HudSnapshotEx } from "../../../screenTypes";
import type { AgentKind, PanelDensity, PanelSectionId } from "../../../types";
import {
  CollapsibleCard,
  MintSwitch,
  ReorderButtons,
  SegmentedControl,
  SettingsRow,
  SettingsSection,
  SettingsSwitchRow,
  pickText,
} from "../settingsShared";

const ALL_PANEL_SECTIONS: readonly PanelSectionId[] = [
  "blocks",
  "tokens",
  "sessions",
  "quotaHistory",
  "planValue",
];

const PREVIEW_SECTIONS = new Set<PanelSectionId>(["blocks", "tokens", "sessions"]);

const SECTION_LABEL_KEYS: Record<PanelSectionId, string> = {
  blocks: "hud.section_quota_details",
  tokens: "hud.section_token_usage",
  sessions: "hud.section_sessions",
  quotaHistory: "hud.section_quota_history",
  planValue: "hud.section_plan_value",
};

function mergeSectionOrder(
  current: PanelSectionId[],
  enabled: PanelSectionId[],
): PanelSectionId[] {
  const next: PanelSectionId[] = [];
  for (const id of current) {
    if (ALL_PANEL_SECTIONS.includes(id) && !next.includes(id)) next.push(id);
  }
  for (const id of enabled) {
    if (ALL_PANEL_SECTIONS.includes(id) && !next.includes(id)) next.push(id);
  }
  for (const id of ALL_PANEL_SECTIONS) {
    if (!next.includes(id)) next.push(id);
  }
  return next;
}

export function PanelSection({
  snapshot,
  resolvedAppearance,
}: {
  snapshot: HudSnapshotEx;
  resolvedAppearance: ResolvedAppearance;
}) {
  const { t, resolvedLang } = useI18n();
  const cfg = snapshot.config;
  const density: PanelDensity = cfg.panel_density ?? "normal";
  const showReset = cfg.panel_show_reset ?? true;
  const light =
    cfg.appearance === "light" ||
    (cfg.appearance === "system" && resolvedAppearance === "light");

  const enabledList = useMemo<PanelSectionId[]>(() => {
    const raw = cfg.panel_sections ?? [];
    const valid = raw.filter((id): id is PanelSectionId =>
      (ALL_PANEL_SECTIONS as readonly string[]).includes(id),
    );
    return valid.length > 0 ? valid : ["blocks", "tokens", "sessions"];
  }, [cfg.panel_sections]);

  const enabledSet = useMemo(() => new Set(enabledList), [enabledList]);

  const [displayOrder, setDisplayOrder] = useState<PanelSectionId[]>(() =>
    mergeSectionOrder(enabledList, enabledList),
  );

  useEffect(() => {
    setDisplayOrder((prev) => mergeSectionOrder(prev, enabledList));
  }, [enabledList]);

  const commitSections = (
    nextDisplayOrder: PanelSectionId[],
    nextEnabled: Set<PanelSectionId>,
  ) => {
    const orderedEnabled = nextDisplayOrder.filter((id) => nextEnabled.has(id));
    setDisplayOrder(nextDisplayOrder);
    void api.updateVisualConfig({ panel_sections: orderedEnabled });
  };

  const toggleSection = (id: PanelSectionId, checked: boolean) => {
    const nextEnabled = new Set(enabledSet);
    if (checked) {
      nextEnabled.add(id);
    } else {
      if (nextEnabled.size <= 1) return;
      nextEnabled.delete(id);
    }
    commitSections(displayOrder, nextEnabled);
  };

  const moveSection = (index: number, delta: -1 | 1) => {
    const target = index + delta;
    if (target < 0 || target >= displayOrder.length) return;
    const nextOrder = [...displayOrder];
    [nextOrder[index], nextOrder[target]] = [nextOrder[target], nextOrder[index]];
    commitSections(nextOrder, enabledSet);
  };

  // Agent ordering list: discovered resting agents + any explicitly ordered agents
  const orderedAgents = useMemo<AgentKind[]>(() => {
    const resting = collectRestingAgents(snapshot, { light }).map((r) => r.agent);
    const saved = (cfg.agent_order ?? []).filter(Boolean) as AgentKind[];
    const merged: AgentKind[] = [];
    for (const a of saved) {
      if (!merged.includes(a) && resting.includes(a)) merged.push(a);
    }
    for (const a of resting) {
      if (!merged.includes(a)) merged.push(a);
    }
    return merged;
  }, [snapshot, light, cfg.agent_order]);

  const moveAgent = (index: number, delta: -1 | 1) => {
    const target = index + delta;
    if (target < 0 || target >= orderedAgents.length) return;
    const next = [...orderedAgents];
    [next[index], next[target]] = [next[target], next[index]];
    void api.updateVisualConfig({ agent_order: next });
  };

  const blocksEnabled = enabledSet.has("blocks");

  return (
    <SettingsSection
      title={pickText(resolvedLang, {
        zh: "面板",
        en: "Panel",
        ja: "パネル",
      })}
    >
      <SettingsRow title={t("hud.density")}>
        <SegmentedControl<PanelDensity>
          ariaLabel={t("hud.density")}
          value={density}
          options={[
            ["comfortable", t("hud.density_relaxed")],
            ["normal", t("hud.density_normal")],
            ["compact", t("hud.density_compact")],
          ]}
          onChange={(next) => void api.updateVisualConfig({ panel_density: next })}
        />
      </SettingsRow>

      {displayOrder.map((sectionId, index) => {
        const label = t(SECTION_LABEL_KEYS[sectionId]);
        const shown = enabledSet.has(sectionId);
        const hasPreview = PREVIEW_SECTIONS.has(sectionId);

        return (
          <Fragment key={sectionId}>
            <SettingsRow
              title={label}
              below={
                hasPreview ? (
                  <div
                    className="rounded-[9px] p-1.5 transition-opacity duration-150"
                    style={{
                      backgroundColor: light ? "#f5f5f7" : "#0b0b0c",
                      opacity: shown ? 1 : 0.3,
                      pointerEvents: "none",
                    }}
                  >
                    <PanelPartPreview section={sectionId} light={light} />
                  </div>
                ) : undefined
              }
            >
              <ReorderButtons
                name={label}
                index={index}
                count={displayOrder.length}
                onMove={(delta) => moveSection(index, delta)}
              />
              <MintSwitch
                checked={shown}
                disabled={shown && enabledSet.size <= 1}
                ariaLabel={label}
                onChange={(next) => toggleSection(sectionId, next)}
              />
            </SettingsRow>

            {sectionId === "blocks" && (
              <SettingsSwitchRow
                label={t("hud.toggle_reset_countdown")}
                description={
                  !blocksEnabled
                    ? pickText(resolvedLang, {
                        zh: "随「额度明细」一起显示，请先开启额度明细。",
                        en: "Shown with Quota details. Enable that section first.",
                        ja: "クォータ詳細と連動して表示されます。",
                      })
                    : undefined
                }
                checked={showReset}
                disabled={!blocksEnabled}
                onChange={(next) =>
                  void api.updateVisualConfig({ panel_show_reset: next })
                }
              />
            )}
          </Fragment>
        );
      })}

      {orderedAgents.length > 1 && (
        <CollapsibleCard
          inline
          title={t("hud.section_agent_order")}
          summary={orderedAgents.length}
        >
          {orderedAgents.map((agent, index) => {
            const label = getAgentMeta(agent).label;
            return (
              <SettingsRow
                key={agent}
                title={label}
                icon={<AgentIcon agent={agent} size={16} light={light} />}
              >
                <ReorderButtons
                  name={label}
                  index={index}
                  count={orderedAgents.length}
                  onMove={(delta) => moveAgent(index, delta)}
                />
              </SettingsRow>
            );
          })}
        </CollapsibleCard>
      )}
    </SettingsSection>
  );
}
