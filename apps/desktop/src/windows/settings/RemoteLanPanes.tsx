import { useState } from "react";
import { Copy, RefreshCw } from "lucide-react";
import { api } from "../../api";
import { agentTools } from "../../agentToolsApi";
import { useI18n } from "../../i18n";
import type { HudSnapshotEx } from "../../screenTypes";
import type { HealthDiagnostics } from "../../types";
import {
  SettingsRow,
  SettingsSection,
  SettingsStatusPill,
  SettingsSwitchRow,
  pickText,
} from "./settingsShared";

interface RemoteLanProps {
  snapshot: HudSnapshotEx;
  health: HealthDiagnostics | null;
  onRefreshDiagnostics: () => Promise<void>;
  onToast: (msg: string) => void;
}

export function RemotePane({
  snapshot,
  health,
  onRefreshDiagnostics,
  onToast,
}: RemoteLanProps) {
  const { t, resolvedLang } = useI18n();
  const cfg = snapshot.config;
  const [showSnippet, setShowSnippet] = useState(false);

  const bridgeUrl =
    snapshot.http_bridge_url ??
    health?.http_bridge_url ??
    `http://127.0.0.1:${cfg.wsl_bridge_port}`;
  const token = snapshot.http_bridge_token ?? "";
  const wslSnippet = `export AGENT_HUD_BRIDGE_URL="${bridgeUrl}"\nexport AGENT_HUD_BRIDGE_TOKEN="${token}"`;

  const copySnippet = async () => {
    await navigator.clipboard.writeText(wslSnippet);
    onToast(t("hooks.copied"));
  };

  return (
    <div className="space-y-6">
      <SettingsSection
        title="WSL2"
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
        <SettingsSwitchRow
          label={t("rules.wsl_scan")}
          description={t("rules.wsl_scan_desc")}
          checked={cfg.wsl_scan_enabled}
          onChange={(next) =>
            void api.updateHudSettings({ wsl_scan_enabled: next })
          }
        />

        <SettingsRow
          title={t(
            health?.http_bridge_alive
              ? "hooks.wsl_bridge_ok"
              : "hooks.wsl_bridge_off",
          )}
          subtitle={bridgeUrl}
        >
          <SettingsStatusPill tone={health?.http_bridge_alive ? "green" : "neutral"}>
            {health?.http_bridge_alive ? `:${cfg.wsl_bridge_port}` : "OFF"}
          </SettingsStatusPill>
        </SettingsRow>

        <SettingsRow
          title={t("settings.diag_wsl")}
          subtitle={
            health && health.wsl_distros.length > 0
              ? t("hooks.wsl_running", { list: health.wsl_distros.join(", ") })
              : t("hooks.wsl_none")
          }
        >
          <SettingsStatusPill
            tone={health && health.wsl_distros.length > 0 ? "green" : "neutral"}
          >
            {health?.wsl_distros.length ?? 0}
          </SettingsStatusPill>
        </SettingsRow>

        <div className="px-3.5 py-2.5 space-y-2">
          <div className="flex items-center justify-between gap-2">
            <button
              type="button"
              onClick={() => setShowSnippet((v) => !v)}
              className="text-[12px] font-medium hover:underline cursor-pointer"
              style={{ color: "var(--hud-accent)" }}
            >
              {t("hooks.wsl_cmd_toggle")}
            </button>
            <button
              type="button"
              onClick={() => void copySnippet()}
              className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] cursor-pointer"
              style={{
                borderColor: "var(--hud-border)",
                backgroundColor: "var(--hud-surface-muted)",
                color: "var(--hud-text-secondary)",
              }}
            >
              <Copy className="h-3 w-3" />
              {t("hooks.copy_cmd")}
            </button>
          </div>
          {showSnippet && (
            <pre
              className="overflow-x-auto hud-scroll rounded-lg border p-2.5 font-mono text-[10.5px]"
              style={{
                borderColor: "var(--hud-border-subtle)",
                backgroundColor: "var(--hud-island-fill)",
                color: "var(--hud-text-secondary)",
              }}
            >
              {wslSnippet}
            </pre>
          )}
          <div className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
            {pickText(resolvedLang, {
              zh: "在 WSL2 终端中导出上述环境变量后，Linux 侧 Hook 会自动回传状态与审批请求。",
              en: "Export these variables in WSL2 so Linux-side hooks report live status and approvals.",
              ja: "WSL2 側で環境変数を設定すると、Linux の Hook が状態を送信します。",
            })}
          </div>
        </div>
      </SettingsSection>
    </div>
  );
}

export function LanPane({
  snapshot,
  health,
  onRefreshDiagnostics,
  onToast,
}: RemoteLanProps) {
  const { t, resolvedLang } = useI18n();
  const bridgeAlive = Boolean(health?.http_bridge_alive);
  const bridgeUrl = snapshot.http_bridge_url ?? health?.http_bridge_url;
  const hasToken = Boolean(snapshot.http_bridge_token);

  const copyInspector = async () => {
    try {
      const info = await agentTools.inspectorInfo();
      await navigator.clipboard.writeText(JSON.stringify(info, null, 2));
      onToast(t("tools.copied"));
    } catch (err) {
      onToast(String(err));
    }
  };

  return (
    <div className="space-y-6">
      <SettingsSection
        title={t("settings.diag_bridge")}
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
          title={t("settings.diag_bridge")}
          subtitle={bridgeUrl ?? t("tools.server_waiting")}
        >
          <SettingsStatusPill tone={bridgeAlive ? "green" : "neutral"}>
            {bridgeAlive ? "READY" : "OFF"}
          </SettingsStatusPill>
        </SettingsRow>

        <SettingsRow
          title={pickText(resolvedLang, {
            zh: "访问令牌",
            en: "Bridge token",
            ja: "ブリッジトークン",
          })}
          subtitle={
            hasToken
              ? `${snapshot.http_bridge_token?.slice(0, 8)}••••••••`
              : "—"
          }
        >
          {hasToken && (
            <button
              type="button"
              onClick={() => {
                void navigator.clipboard.writeText(snapshot.http_bridge_token ?? "");
                onToast(t("tools.copied"));
              }}
              className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] cursor-pointer"
              style={{
                borderColor: "var(--hud-border)",
                backgroundColor: "var(--hud-surface-muted)",
                color: "var(--hud-text-secondary)",
              }}
            >
              <Copy className="h-3 w-3" />
              {t("hooks.copy_btn")}
            </button>
          )}
        </SettingsRow>

        <SettingsRow title={t("clients.lan_listener")} />
        <SettingsRow
          title={t("tools.browser")}
          subtitle={t("tools.browser_help")}
        >
          <button
            type="button"
            onClick={() => void copyInspector()}
            className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-[11px] cursor-pointer"
            style={{
              borderColor: "var(--hud-border)",
              backgroundColor: "var(--hud-surface-muted)",
              color: "var(--hud-text)",
            }}
          >
            <Copy className="h-3 w-3" />
            {t("tools.copy_inspector")}
          </button>
        </SettingsRow>

        <SettingsRow
          title={pickText(resolvedLang, {
            zh: "局域网配对状态",
            en: "LAN companion readiness",
            ja: "LAN ペアリング状態",
          })}
          subtitle={pickText(resolvedLang, {
            zh: "默认仅绑定本机回环地址，确保会话数据与凭据不离开本机。",
            en: "Bound to localhost by default so sessions and credentials stay on this machine.",
            ja: "デフォルトではローカルホストのみにバインドされ安全です。",
          })}
        >
          <SettingsStatusPill tone="blue">127.0.0.1</SettingsStatusPill>
        </SettingsRow>
      </SettingsSection>
    </div>
  );
}
