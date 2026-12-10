import { Fragment, useCallback, useEffect, useMemo, useState } from "react";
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
import {
  DEFAULT_PANEL_SECTIONS,
  isPanelSectionId,
  loadPanelOrder,
  mergeSectionOrder,
  moveItem,
  savePanelOrder,
} from "./panelOrder";
import { useListDrag } from "./useListDrag";

const PREVIEW_SECTIONS = new Set<PanelSectionId>(["blocks", "tokens", "sessions"]);

const SECTION_LABEL_KEYS: Record<PanelSectionId, string> = {
  blocks: "hud.section_quota_details",
  tokens: "hud.section_token_usage",
  sessions: "hud.section_sessions",
  quotaHistory: "hud.section_quota_history",
  planValue: "hud.section_plan_value",
};

/** Outline shown while a row is dragged over its landing slot. */
function dropOutline(active: boolean): string | undefined {
  return active ? "2px dashed var(--hud-accent)" : undefined;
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
    const valid = raw.filter(isPanelSectionId);
    return valid.length > 0 ? valid : [...DEFAULT_PANEL_SECTIONS];
  }, [cfg.panel_sections]);

  const enabledSet = useMemo(() => new Set(enabledList), [enabledList]);

  const [displayOrder, setDisplayOrder] = useState<PanelSectionId[]>(() =>
    mergeSectionOrder(loadPanelOrder(), enabledList),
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
    savePanelOrder(nextDisplayOrder);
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

  const moveSection = useCallback(
    (from: number, to: number) => {
      const next = moveItem(displayOrder, from, to);
      if (next === displayOrder) return;
      commitSections([...next], enabledSet);
    },
    [displayOrder, enabledSet],
  );

  const sectionDrag = useListDrag(displayOrder.length, moveSection);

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

  const [agentOrder, setAgentOrder] = useState<AgentKind[]>(orderedAgents);
  useEffect(() => setAgentOrder(orderedAgents), [orderedAgents]);

  const moveAgent = useCallback(
    (from: number, to: number) => {
      const next = moveItem(agentOrder, from, to);
      if (next === agentOrder) return;
      setAgentOrder([...next]);
      void api.updateVisualConfig({ agent_order: [...next] });
    },
    [agentOrder],
  );

  const agentDrag = useListDrag(agentOrder.length, moveAgent);

  const blocksEnabled = enabledSet.has("blocks");

  return (
    <SettingsSection
      title={pickText(resolvedLang, {
        zh: "面板",
        en: "Panel",
        ja: "パネル",
      })}
      footer={pickText(resolvedLang, {
        zh: "拖动一行，或用 Alt+↑/↓ 调整顺序；顺序会保存并在重启后保留。",
        en: "Drag a row, or use Alt+↑/↓, to reorder. The order is saved and survives a restart.",
        ja: "行をドラッグ、または Alt+↑/↓ で並べ替えます。順序は保存され再起動後も保持されます。",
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
        const active = sectionDrag.dragIndex === index || sectionDrag.overIndex === index;

        return (
          <Fragment key={sectionId}>
            <div
              {...sectionDrag.rowProps(index)}
              style={{ outline: dropOutline(active), outlineOffset: "-2px" }}
            >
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
                  onMove={(delta) => moveSection(index, index + delta)}
                />
                <MintSwitch
                  checked={shown}
                  disabled={shown && enabledSet.size <= 1}
                  ariaLabel={label}
                  onChange={(next) => toggleSection(sectionId, next)}
                />
              </SettingsRow>
            </div>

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

      {agentOrder.length > 1 && (
        <CollapsibleCard
          inline
          title={t("hud.section_agent_order")}
          summary={agentOrder.length}
        >
          {agentOrder.map((agent, index) => {
            const label = getAgentMeta(agent).label;
            const active = agentDrag.dragIndex === index || agentDrag.overIndex === index;
            return (
              <div
                key={agent}
                {...agentDrag.rowProps(index)}
                style={{ outline: dropOutline(active), outlineOffset: "-2px" }}
              >
                <SettingsRow
                  title={label}
                  icon={<AgentIcon agent={agent} size={16} light={light} />}
                >
                  <ReorderButtons
                    name={label}
                    index={index}
                    count={agentOrder.length}
                    onMove={(delta) => moveAgent(index, index + delta)}
                  />
                </SettingsRow>
              </div>
            );
          })}
        </CollapsibleCard>
      )}
    </SettingsSection>
  );
}
