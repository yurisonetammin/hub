import { useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import { api } from "../../../api";
import type { ResolvedAppearance } from "../../../appearance";
import { ScreenManager } from "../../../components/ScreenManager";
import { useI18n } from "../../../i18n";
import type { HudSnapshotEx, MonitorInfoViewEx } from "../../../screenTypes";
import type { DockSide, RailSnapMode } from "../../../types";
import {
  SegmentedControl,
  SettingsRow,
  SettingsSection,
  SettingsSwitchRow,
  pickText,
} from "../settingsShared";
import { HudSection } from "./HudSection";
import { PanelSection } from "./PanelSection";

export interface DisplayPaneProps {
  snapshot: HudSnapshotEx;
  resolvedAppearance: ResolvedAppearance;
  monitors: MonitorInfoViewEx[];
  onRefreshMonitors: () => void;
  onToast: (msg: string) => void;
}

export function DisplayPane({
  snapshot,
  resolvedAppearance,
  monitors,
  onRefreshMonitors,
  onToast,
}: DisplayPaneProps) {
  const { t, resolvedLang } = useI18n();
  const cfg = snapshot.config;

  const defaultScreenId =
    cfg.screen_id ??
    monitors.find((m) => m.is_primary)?.screen_id ??
    monitors[0]?.screen_id ??
    "";
  const [selectedScreenId, setSelectedScreenId] = useState(defaultScreenId);

  useEffect(() => {
    if (
      monitors.length > 0 &&
      !monitors.some((m) => m.screen_id === selectedScreenId)
    ) {
      setSelectedScreenId(defaultScreenId);
    }
  }, [monitors, selectedScreenId, defaultScreenId]);

  const activeMonitor =
    monitors.find((m) => m.screen_id === selectedScreenId) ?? monitors[0];
  const activeScreen = snapshot.screens.find(
    (s) => s.screen_id === activeMonitor?.screen_id,
  );
  const screenEnabled = activeScreen?.enabled ?? true;
  const dockSide: DockSide = activeScreen?.dock_side ?? cfg.dock_side;

  const showMessages = cfg.show_messages ?? true;
  const showRequests = cfg.show_requests ?? true;
  const showFlights = cfg.show_agent_flights ?? true;

  const toggleScreenHud = (next: boolean) => {
    if (activeMonitor) {
      void api.setScreenEnabled(activeMonitor.screen_id, next).then(onRefreshMonitors);
    } else {
      void api.setHudOnAllScreens(next);
    }
  };

  return (
    <div className="space-y-6">
      {/* Section 1: On this screen */}
      <SettingsSection
        title={pickText(resolvedLang, {
          zh: "这块屏幕显示",
          en: "On this screen",
          ja: "この画面の表示",
        })}
      >
        {monitors.length > 1 && (
          <SettingsRow
            title={t("screens.title")}
            subtitle={pickText(resolvedLang, {
              zh: "选择要配置的物理显示器。",
              en: "Choose the monitor whose HUD you are configuring.",
              ja: "設定するモニターを選択します。",
            })}
          >
            <select
              aria-label={t("screens.title")}
              value={activeMonitor?.screen_id ?? ""}
              onChange={(e) => setSelectedScreenId(e.target.value)}
              className="rounded-md border px-2.5 py-1 text-[12px] outline-none cursor-pointer"
              style={{
                backgroundColor: "var(--hud-popover)",
                borderColor: "var(--hud-border)",
                color: "var(--hud-text)",
              }}
            >
              {monitors.map((m) => (
                <option key={m.screen_id} value={m.screen_id}>
                  {t("rules.monitor_item", { num: m.index + 1, name: m.name })}
                  {m.is_primary ? t("rules.monitor_primary") : ""}
                </option>
              ))}
            </select>
          </SettingsRow>
        )}

        <SettingsSwitchRow
          label={t("hud.show_on_screen")}
          checked={screenEnabled}
          onChange={toggleScreenHud}
        />
        {activeMonitor && cfg.hud_mode === "notch" && (
          <SettingsSwitchRow
            label={t("notch.merge_bubbles")}
            checked={activeScreen?.merge_notch_bubbles ?? true}
            disabled={!screenEnabled}
            onChange={(next) => void api.setScreenNotchBubbles(activeMonitor.screen_id, next)}
          />
        )}

        <SettingsSwitchRow
          label={t("hud.toggle_messages")}
          description={pickText(resolvedLang, {
            zh: "显示智能体回复卡片与完成提醒。",
            en: "Show reply cards when agents finish or answer.",
            ja: "エージェントの返信カードを表示します。",
          })}
          checked={showMessages}
          disabled={!screenEnabled}
          onChange={(next) => void api.updateVisualConfig({ show_messages: next })}
        />

        <SettingsSwitchRow
          label={t("hud.toggle_interactions")}
          description={pickText(resolvedLang, {
            zh: "显示待审批、计划确认与提问交互卡片。",
            en: "Show approval, plan review and question cards.",
            ja: "承認・質問・計画確認カードを表示します。",
          })}
          checked={showRequests}
          disabled={!screenEnabled}
          onChange={(next) => void api.updateVisualConfig({ show_requests: next })}
        />

        <SettingsSwitchRow
          label={t("hud.toggle_agent_messages")}
          description={pickText(resolvedLang, {
            zh: "一个智能体向另一个智能体发送消息时的纸飞机动效。",
            en: "Show flight indicator when one agent messages another.",
            ja: "エージェント間のメッセージ送信アニメーションを表示します。",
          })}
          checked={showFlights}
          disabled={!screenEnabled}
          onChange={(next) =>
            void api.updateVisualConfig({ show_agent_flights: next })
          }
        />
      </SettingsSection>

      {/* Section 2: HUD live preview & geometry */}
      <HudSection snapshot={snapshot} resolvedAppearance={resolvedAppearance} />

      {/* Section 3: Panel density, sections & agent order */}
      <PanelSection snapshot={snapshot} resolvedAppearance={resolvedAppearance} />

      {/* Section 4: All screens & docking */}
      <SettingsSection
        title={t("hud.section_all_screens")}
        action={
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={onRefreshMonitors}
              className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] transition hover:opacity-90 cursor-pointer"
              style={{
                borderColor: "var(--hud-border)",
                backgroundColor: "var(--hud-card)",
                color: "var(--hud-text-secondary)",
              }}
            >
              <RefreshCw className="h-3 w-3" />
              {t("quota.refresh")}
            </button>
            <button
              type="button"
              onClick={() => {
                void api.repositionWindows();
                onToast(t("tray.reposition"));
              }}
              className="rounded-md px-2.5 py-1 text-[11px] font-medium text-white transition hover:opacity-90 cursor-pointer"
              style={{ backgroundColor: "var(--hud-accent)" }}
            >
              {t("tray.reposition")}
            </button>
          </div>
        }
      >
        <SettingsSwitchRow
          label={t("screens.all")}
          checked={cfg.hud_on_all_screens ?? false}
          onChange={(next) =>
            void api.setHudOnAllScreens(next).then(onRefreshMonitors)
          }
        />

        <SettingsRow title={t("rail.switch_dock")}>
          <SegmentedControl<DockSide>
            ariaLabel={t("rail.switch_dock")}
            value={dockSide}
            options={[
              ["left", t("settings.origin_left")],
              ["right", t("settings.origin_right")],
              ["top", t("settings.origin_top")],
              ["bottom", t("settings.origin_bottom")],
            ]}
            onChange={(side) => {
              if (activeMonitor) {
                void api.setScreenDockSide(activeMonitor.screen_id, side);
              } else {
                void api.setDockSide(side);
              }
            }}
          />
        </SettingsRow>

        <SettingsSwitchRow
          label={t("rules.auto_hide")}
          description={t("rules.auto_hide_desc")}
          checked={cfg.rail_auto_hide}
          onChange={(next) => void api.updateVisualConfig({ rail_auto_hide: next })}
        />

        <SettingsRow title={t("rules.snap_mode")} subtitle={t("settings.snap_mode_desc")}>
          <SegmentedControl<RailSnapMode>
            ariaLabel={t("rules.snap_mode")}
            value={cfg.rail_snap_mode}
            options={[
              ["free", t("rules.snap_free")],
              ["thirds", t("rules.snap_thirds")],
            ]}
            onChange={(mode) =>
              void api.updateVisualConfig({ rail_snap_mode: mode })
            }
          />
        </SettingsRow>

        <SettingsSwitchRow
          label={t("rules.fullscreen_hide")}
          description={t("rules.fullscreen_hide_desc")}
          checked={cfg.hide_on_fullscreen}
          onChange={(next) =>
            void api.updateHudSettings({ hide_on_fullscreen: next })
          }
        />

        {monitors.length > 0 && (
          <div className="p-3.5">
            <ScreenManager
              snapshot={snapshot}
              monitors={monitors}
              onRefresh={onRefreshMonitors}
            />
          </div>
        )}
      </SettingsSection>
    </div>
  );
}
