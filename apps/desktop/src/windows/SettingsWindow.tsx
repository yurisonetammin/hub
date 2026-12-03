import { useEffect, useState, type ReactNode } from "react";
import { api } from "../api";
import type { ResolvedAppearance } from "../appearance";
import { BotMark } from "../components/BotMark";
import { HUDGlow } from "../glow";
import { useI18n } from "../i18n";
import type { HudSnapshotEx, MonitorInfoViewEx } from "../screenTypes";
import type {
  GlowEffect,
  GlowStyle,
  HealthDiagnostics,
  HookConfigStatus,
} from "../types";
import { AgentsPane } from "./settings/agents/AgentsPane";
import { DisplayPane } from "./settings/display/DisplayPane";
import {
  ExperimentalPane,
  UpdatesPane,
  type BotPreviewRenderer,
} from "./settings/ExperimentalUpdatesPanes";
import { GeneralPane } from "./settings/GeneralPane";
import type { GlowPreviewRenderProps } from "./settings/GlowStudioPane";
import { PricesPane } from "./settings/PricesPane";
import { RelaysPane } from "./settings/RelaysPane";
import { LanPane, RemotePane } from "./settings/RemoteLanPanes";
import { pickText } from "./settings/settingsShared";
import {
  SETTINGS_NAV_ITEMS,
  SettingsSidebar,
  normalizeSettingsSection,
  type SettingsSectionId,
} from "./settings/SettingsSidebar";
import { SubscriptionsPane } from "./settings/SubscriptionsPane";

export type { SettingsSectionId };

export interface SettingsWindowProps {
  snapshot: HudSnapshotEx;
  resolvedAppearance: ResolvedAppearance;
  initialSection?: string | null;
  renderBotPreview?: BotPreviewRenderer;
  renderGlowPreview?: (props: GlowPreviewRenderProps) => ReactNode;
}

export function SettingsWindow({
  snapshot,
  resolvedAppearance,
  initialSection,
  renderBotPreview,
  renderGlowPreview,
}: SettingsWindowProps) {
  const { t, resolvedLang } = useI18n();
  const [section, setSection] = useState<SettingsSectionId>(() =>
    normalizeSettingsSection(initialSection),
  );
  const [monitors, setMonitors] = useState<MonitorInfoViewEx[]>([]);
  const [health, setHealth] = useState<HealthDiagnostics | null>(null);
  const [hookConfigs, setHookConfigs] = useState<HookConfigStatus[]>([]);
  const [toast, setToast] = useState<string | null>(null);

  const glowStyle: GlowStyle = snapshot.config.glow_style ?? "blur";
  const glowEffect: GlowEffect = snapshot.config.glow_effect ?? "breathe";
  const livingBots: boolean = snapshot.config.living_bots ?? true;

  const showToast = (msg: string) => {
    setToast(msg);
    window.setTimeout(() => {
      setToast((cur) => (cur === msg ? null : cur));
    }, 3200);
  };

  const refreshMonitors = async () => {
    try {
      const list = await api.listMonitors();
      setMonitors(list as MonitorInfoViewEx[]);
    } catch {
      // ignore outside tauri
    }
  };

  const refreshDiagnostics = async () => {
    try {
      const diag = await api.getHealthDiagnostics();
      setHealth(diag);
      setHookConfigs(diag.agents);
    } catch {
      // ignore outside tauri
    }
  };

  const handleRefreshQuotas = async () => {
    try {
      const snap = await api.refreshAccountQuotas();
      showToast(
        t("quota.toast_refreshed", {
          count: snap.accounts.filter((a) => !a.id.startsWith("relay:")).length,
        }),
      );
    } catch (err) {
      showToast(t("quota.toast_fail", { err: String(err) }));
    }
  };

  const handleRepositionHud = () => {
    void api.repositionWindows();
    showToast(t("tray.reposition"));
  };

  useEffect(() => {
    void refreshMonitors();
    void refreshDiagnostics();
    let off: (() => void) | undefined;
    void api
      .subscribeSettingsSection((next) => {
        setSection(normalizeSettingsSection(next));
      })
      .then((fn) => {
        off = fn;
      })
      .catch(() => {});
    return () => {
      if (off) off();
    };
  }, []);

  const defaultBotPreview: BotPreviewRenderer = (p) => (
    <BotMark
      agent={p.agent}
      status={p.status}
      size={p.size}
      enabled={p.enabled}
      reducedMotion={p.reducedMotion}
      theme={p.theme}
    />
  );

  const defaultGlowPreview = (p: GlowPreviewRenderProps) => (
    <HUDGlow
      style={p.style}
      effect={p.effect}
      color={p.color}
      secondaryColor={p.secondaryColor}
      active={p.active}
      reducedMotion={p.reducedMotion}
      pulseSeq={p.pulseSeq}
      pulseOrigin={p.pulseOrigin}
      edge="card"
      radius={16}
    />
  );

  const currentNav =
    SETTINGS_NAV_ITEMS.find((n) => n.id === section) ?? SETTINGS_NAV_ITEMS[1];

  return (
    <div
      className="flex h-full w-full overflow-hidden select-text"
      style={{ backgroundColor: "var(--hud-bg)", color: "var(--hud-text)" }}
    >
      <SettingsSidebar
        activeSection={section}
        onSelect={setSection}
        onOpenStatistics={() => void api.openStatisticsWindow()}
        onRefreshQuotas={() => void handleRefreshQuotas()}
        onRepositionHud={handleRepositionHud}
        appVersion={health?.app_version ?? "0.7.1"}
      />

      <main className="flex flex-1 min-w-0 flex-col overflow-hidden">
        <header
          className="shrink-0 border-b px-7 pt-5 pb-3.5"
          style={{ borderColor: "var(--hud-border-subtle)" }}
        >
          <div className="mx-auto flex max-w-3xl items-start justify-between gap-4">
            <div className="min-w-0">
              <h1
                className="text-[20px] font-bold leading-tight tracking-tight"
                style={{ color: "var(--hud-text)" }}
              >
                {t(currentNav.labelKey)}
              </h1>
              <p
                className="mt-1 text-[12px] leading-snug"
                style={{ color: "var(--hud-text-muted)" }}
              >
                {pickText(resolvedLang, currentNav.desc)}
              </p>
            </div>
            {toast && (
              <div
                className="shrink-0 rounded-lg border px-3 py-1.5 text-[11.5px] font-medium"
                style={{
                  borderColor: "var(--hud-accent)",
                  backgroundColor: "var(--hud-accent-soft)",
                  color: "var(--hud-accent)",
                }}
              >
                {toast}
              </div>
            )}
          </div>
        </header>

        <div className="flex-1 overflow-y-auto hud-scroll">
          <div className="mx-auto max-w-3xl px-7 py-5">
            {section === "general" && (
              <GeneralPane snapshot={snapshot} onToast={showToast} />
            )}

            {section === "display" && (
              <DisplayPane
                snapshot={snapshot}
                resolvedAppearance={resolvedAppearance}
                monitors={monitors}
                onRefreshMonitors={() => void refreshMonitors()}
                onToast={showToast}
              />
            )}

            {section === "agents" && (
              <AgentsPane
                snapshot={snapshot}
                hookConfigs={hookConfigs}
                onRefreshDiagnostics={refreshDiagnostics}
                onToast={showToast}
              />
            )}

            {section === "relays" && (
              <RelaysPane snapshot={snapshot} onToast={showToast} />
            )}

            {section === "prices" && (
              <PricesPane snapshot={snapshot} onToast={showToast} />
            )}

            {section === "remote" && (
              <RemotePane
                snapshot={snapshot}
                health={health}
                onRefreshDiagnostics={refreshDiagnostics}
                onToast={showToast}
              />
            )}

            {section === "lan" && (
              <LanPane
                snapshot={snapshot}
                health={health}
                onRefreshDiagnostics={refreshDiagnostics}
                onToast={showToast}
              />
            )}

            {section === "subscriptions" && (
              <SubscriptionsPane snapshot={snapshot} onToast={showToast} />
            )}

            {section === "experimental" && (
              <ExperimentalPane
                snapshot={snapshot}
                resolvedAppearance={resolvedAppearance}
                glowStyle={glowStyle}
                glowEffect={glowEffect}
                livingBots={livingBots}
                onChangeGlowVisuals={(style, effect) =>
                  void api.setGlowVisuals({
                    glow_style: style,
                    glow_effect: effect,
                  })
                }
                onToggleLivingBots={(enabled) => void api.setLivingBots(enabled)}
                renderBotPreview={renderBotPreview ?? defaultBotPreview}
                renderGlowPreview={renderGlowPreview ?? defaultGlowPreview}
                onToast={showToast}
              />
            )}

            {section === "updates" && (
              <UpdatesPane
                snapshot={snapshot}
                health={health}
                onRefreshDiagnostics={refreshDiagnostics}
                onToast={showToast}
              />
            )}
          </div>
        </div>
      </main>
    </div>
  );
}

export default SettingsWindow;
