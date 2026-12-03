import type { ReactNode } from "react";
import { Activity, RefreshCw, ShieldCheck } from "lucide-react";
import { api } from "../../api";
import type { ResolvedAppearance } from "../../appearance";
import { AgentIcon, getAgentMeta } from "../../components/AgentBadge";
import { SystemSettingsSection } from "../../components/SystemSettingsSection";
import { useI18n } from "../../i18n";
import type { HudSnapshotEx } from "../../screenTypes";
import type {
  AgentKind,
  GlowEffect,
  GlowStyle,
  HealthDiagnostics,
  MotionLevel,
  SessionStatus,
} from "../../types";
import {
  GlowStudioPane,
  type GlowPreviewRenderProps,
} from "./GlowStudioPane";
import {
  SegmentedControl,
  SettingsRow,
  SettingsSection,
  SettingsStatusPill,
  SettingsSwitchRow,
  pickText,
} from "./settingsShared";

export type BotPreviewRenderer = (props: {
  agent: AgentKind;
  status: SessionStatus;
  size: number;
  enabled: boolean;
  reducedMotion: boolean;
  theme: ResolvedAppearance;
}) => ReactNode;

const PREVIEW_BOTS: ReadonlyArray<{
  agent: AgentKind;
  status: SessionStatus;
  stateKey: string;
}> = [
  { agent: "claude_code", status: "running", stateKey: "status.running" },
  { agent: "codex", status: "waiting_approval", stateKey: "status.waiting_approval" },
  { agent: "antigravity", status: "done", stateKey: "status.done" },
  { agent: "cursor", status: "idle", stateKey: "status.idle" },
  { agent: "gemini_cli", status: "error", stateKey: "status.error" },
];

export function ExperimentalPane({
  snapshot,
  resolvedAppearance,
  glowStyle,
  glowEffect,
  livingBots,
  onChangeGlowVisuals,
  onToggleLivingBots,
  renderBotPreview,
  renderGlowPreview,
  onToast,
}: {
  snapshot: HudSnapshotEx;
  resolvedAppearance: ResolvedAppearance;
  glowStyle: GlowStyle;
  glowEffect: GlowEffect;
  livingBots: boolean;
  onChangeGlowVisuals: (style: GlowStyle, effect: GlowEffect) => void;
  onToggleLivingBots: (enabled: boolean) => void;
  renderBotPreview?: BotPreviewRenderer;
  renderGlowPreview?: (props: GlowPreviewRenderProps) => ReactNode;
  onToast: (msg: string) => void;
}) {
  const { t } = useI18n();
  const cfg = snapshot.config;
  const reducedMotion = cfg.motion_level === "reduced";

  return (
    <div className="space-y-6">
      {/* Living Bots + Motion Level */}
      <SettingsSection
        title={t("settings.living_bots_title")}
        description={t("settings.living_bots_desc")}
      >
        <SettingsSwitchRow
          label={t("settings.living_bots_toggle")}
          description={t("settings.living_bots_hint")}
          checked={livingBots}
          onChange={onToggleLivingBots}
        />

        <div className="px-3.5 py-3">
          <div className="grid grid-cols-5 gap-2">
            {PREVIEW_BOTS.map(({ agent, status, stateKey }) => {
              const meta = getAgentMeta(agent);
              return (
                <div
                  key={agent}
                  className="flex flex-col items-center gap-1.5 rounded-xl border p-2.5 text-center"
                  style={{
                    backgroundColor: "var(--hud-surface-muted)",
                    borderColor: "var(--hud-border-subtle)",
                  }}
                >
                  <div
                    className={`flex h-10 w-10 items-center justify-center rounded-xl ring-1 ${meta.badgeBg} ${meta.badgeText} ${meta.ring}`}
                  >
                    {renderBotPreview ? (
                      renderBotPreview({
                        agent,
                        status,
                        size: 30,
                        enabled: livingBots,
                        reducedMotion,
                        theme: resolvedAppearance,
                      })
                    ) : (
                      <AgentIcon agent={agent} size={20} />
                    )}
                  </div>
                  <div
                    className="w-full truncate text-[11px] font-medium"
                    style={{ color: "var(--hud-text)" }}
                  >
                    {meta.label}
                  </div>
                  <div
                    className="w-full truncate text-[10px]"
                    style={{ color: "var(--hud-text-muted)" }}
                  >
                    {t(stateKey)}
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        <SettingsRow title={t("rules.motion")}>
          <SegmentedControl<MotionLevel>
            ariaLabel={t("rules.motion")}
            value={cfg.motion_level}
            options={[
              ["full", t("rules.motion_full")],
              ["subtle", t("rules.motion_subtle")],
              ["reduced", t("rules.motion_reduced")],
            ]}
            onChange={(level) => void api.updateVisualConfig({ motion_level: level })}
          />
        </SettingsRow>
      </SettingsSection>

      {/* Edge Glow Studio (WebGPU / Canvas 2D) */}
      <GlowStudioPane
        snapshot={snapshot}
        glowStyle={glowStyle}
        glowEffect={glowEffect}
        onChangeGlowVisuals={onChangeGlowVisuals}
        renderGlowPreview={renderGlowPreview}
        onToast={onToast}
      />
    </div>
  );
}

export function UpdatesPane({
  snapshot,
  health,
  onRefreshDiagnostics,
  onToast,
}: {
  snapshot: HudSnapshotEx;
  health: HealthDiagnostics | null;
  onRefreshDiagnostics: () => Promise<void>;
  onToast: (msg: string) => void;
}) {
  const { t, resolvedLang } = useI18n();
  const version = health?.app_version?.trim() || "";

  return (
    <div className="space-y-6">
      <SettingsSection
        title={t("settings.sidebar_updates")}
        action={
          <button
            type="button"
            onClick={() => void onRefreshDiagnostics()}
            className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] cursor-pointer"
            style={{
              borderColor: "var(--hud-border)",
              backgroundColor: "var(--hud-card)",
              color: "var(--hud-text-secondary)",
            }}
          >
            <RefreshCw className="h-3 w-3" />
            {t("hooks.refresh")}
          </button>
        }
      >
        <SettingsRow
          title={version ? `Agent HUD v${version}` : t("clients.version_unknown")}
          subtitle={pickText(resolvedLang, {
            zh: "当前构建只提供诊断刷新、Hook 路径检查和安装包内的 WebView2 引导。没有签名应用内更新。",
            en: "This build can refresh diagnostics and show the hook path. WebView2 ships as a bootstrapper. Signed in-app update is not available.",
            ja: "このビルドは診断の更新と Hook パスの表示に対応します。WebView2 はブートストラップ同梱です。署名付きアプリ内更新はありません。",
          })}
        >
          <SettingsStatusPill tone="green">
            {t("settings.version_live")}
          </SettingsStatusPill>
        </SettingsRow>

        <SettingsRow
          title={t("settings.diag_pipe")}
          subtitle={health?.pipe_name ?? snapshot.pipe_name}
          icon={<Activity className="h-4 w-4" style={{ color: "var(--hud-accent)" }} />}
        >
          <SettingsStatusPill tone={health?.pipe_alive ? "green" : "red"}>
            {health
              ? `${health.pipe_alive ? "OK" : "DOWN"}${
                  health.pipe_latency_ms != null ? ` · ${health.pipe_latency_ms}ms` : ""
                }`
              : "—"}
          </SettingsStatusPill>
        </SettingsRow>

        <SettingsRow
          title={t("settings.diag_bridge")}
          subtitle={health?.http_bridge_url ?? snapshot.http_bridge_url ?? "—"}
          icon={<ShieldCheck className="h-4 w-4" style={{ color: "var(--hud-mint)" }} />}
        >
          <SettingsStatusPill tone={health?.http_bridge_alive ? "green" : "neutral"}>
            {health?.http_bridge_alive ? "ONLINE" : "OFF"}
          </SettingsStatusPill>
        </SettingsRow>

        <SettingsRow
          title={t("hooks.hook_exe_ok")}
          subtitle={health?.hook_exe_path ?? snapshot.hook_exe_path ?? t("hooks.hook_exe_missing")}
        >
          <SettingsStatusPill tone={health?.hook_exe_exists ? "green" : "amber"}>
            {health?.hook_exe_exists ? "READY" : "MISSING"}
          </SettingsStatusPill>
        </SettingsRow>
      </SettingsSection>

      <SettingsSection title={t("rules.system_title")}>
        <div className="p-3.5">
          <SystemSettingsSection
            language={snapshot.config.language}
            webviewRecoveries={health?.webview_recoveries ?? 0}
            onToast={onToast}
          />
        </div>
      </SettingsSection>
    </div>
  );
}
