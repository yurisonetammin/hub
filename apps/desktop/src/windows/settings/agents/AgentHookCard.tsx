import { useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Copy,
  Download,
  FlaskConical,
  Trash2,
} from "lucide-react";
import { api } from "../../../api";
import { getAgentMeta } from "../../../components/AgentBadge";
import { useI18n } from "../../../i18n";
import type { AgentKind, E2eHookTestResult, HookConfigStatus } from "../../../types";
import {
  SettingsRow,
  SettingsSection,
  SettingsStatusPill,
} from "../settingsShared";

interface Props {
  agent: AgentKind;
  hookConfig?: HookConfigStatus;
  onRefreshDiagnostics: () => Promise<void>;
  onToast: (msg: string) => void;
}

export function AgentHookCard({
  agent,
  hookConfig,
  onRefreshDiagnostics,
  onToast,
}: Props) {
  const { t } = useI18n();
  const meta = getAgentMeta(agent);
  const [showJson, setShowJson] = useState(false);
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<E2eHookTestResult | null>(null);

  const handleInstall = async () => {
    try {
      await api.installHookConfig(agent);
      await onRefreshDiagnostics();
      onToast(t("hooks.toast_installed", { agent: meta.label }));
    } catch (err) {
      onToast(String(err));
    }
  };

  const handleUninstall = async () => {
    try {
      await api.uninstallHookConfig(agent);
      await onRefreshDiagnostics();
      onToast(t("hooks.toast_uninstalled", { agent: meta.label }));
    } catch (err) {
      onToast(String(err));
    }
  };

  const handleCopyJson = async () => {
    if (!hookConfig) return;
    await navigator.clipboard.writeText(hookConfig.preview_json);
    onToast(`${t("hooks.copy_cmd")}: ${meta.label}`);
  };

  const handleRunTest = async () => {
    if (testing) return;
    setTesting(true);
    try {
      const res = await api.runE2eHookTest(agent);
      setTestResult(res);
      onToast(
        res.passed
          ? t("hooks.toast_e2e_ok", { agent: meta.label, ms: res.elapsed_ms })
          : t("hooks.toast_e2e_fail", { agent: meta.label, code: res.exit_code }),
      );
    } catch (err) {
      onToast(String(err));
    } finally {
      setTesting(false);
    }
  };

  return (
    <SettingsSection
      title={t("settings.agents_hooks_title")}
      description={hookConfig?.config_path}
    >
      <SettingsRow
        title={
          hookConfig?.installed
            ? hookConfig.stale_path
              ? t("hooks.stale_path")
              : t("hooks.installed")
            : t("hooks.not_installed")
        }
        subtitle={hookConfig?.note ?? undefined}
        icon={
          hookConfig?.installed ? (
            hookConfig.stale_path ? (
              <AlertTriangle className="h-4 w-4 text-amber-400" />
            ) : (
              <CheckCircle2 className="h-4 w-4" style={{ color: "var(--hud-mint)" }} />
            )
          ) : undefined
        }
      >
        {hookConfig && (
          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              onClick={() => void handleCopyJson()}
              className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] cursor-pointer"
              style={{
                borderColor: "var(--hud-border)",
                backgroundColor: "var(--hud-card)",
                color: "var(--hud-text-secondary)",
              }}
            >
              <Copy className="h-3 w-3" />
              {t("hooks.copy_btn")}
            </button>
            <button
              type="button"
              disabled={testing}
              onClick={() => void handleRunTest()}
              className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] disabled:opacity-50 cursor-pointer"
              style={{
                borderColor: "var(--hud-border)",
                backgroundColor: "var(--hud-card)",
                color: "var(--hud-text-secondary)",
              }}
            >
              <FlaskConical className="h-3 w-3" />
              {t(testing ? "hooks.e2e_testing" : "hooks.e2e_test")}
            </button>
            <button
              type="button"
              onClick={() => void handleInstall()}
              className="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium text-white cursor-pointer"
              style={{ backgroundColor: "var(--hud-accent)" }}
            >
              <Download className="h-3 w-3" />
              {t(hookConfig.installed ? "hooks.reinstall" : "hooks.install")}
            </button>
            {hookConfig.installed && (
              <button
                type="button"
                onClick={() => void handleUninstall()}
                className="inline-flex items-center justify-center rounded-md border border-rose-500/35 bg-rose-500/15 p-1 text-rose-400 cursor-pointer"
                title={t("hooks.uninstall")}
              >
                <Trash2 className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
        )}
      </SettingsRow>

      {testResult && (
        <SettingsRow
          title={
            testResult.passed
              ? t("hooks.e2e_pass", { ms: testResult.elapsed_ms })
              : t("hooks.e2e_fail", { code: testResult.exit_code })
          }
          subtitle={testResult.stderr || testResult.stdout || undefined}
        >
          <SettingsStatusPill tone={testResult.passed ? "green" : "red"}>
            {testResult.passed ? "PASS" : `EXIT ${testResult.exit_code}`}
          </SettingsStatusPill>
        </SettingsRow>
      )}

      {hookConfig && (
        <div className="px-3.5 py-2.5 space-y-2">
          <button
            type="button"
            onClick={() => setShowJson((v) => !v)}
            className="text-[11.5px] font-medium hover:underline cursor-pointer"
            style={{ color: "var(--hud-accent)" }}
          >
            {t("hooks.preview_json")}
          </button>
          {showJson && (
            <pre
              className="max-h-44 overflow-auto hud-scroll rounded-lg border p-2.5 font-mono text-[10.5px]"
              style={{
                borderColor: "var(--hud-border-subtle)",
                backgroundColor: "var(--hud-island-fill)",
                color: "var(--hud-text-secondary)",
              }}
            >
              {hookConfig.preview_json}
            </pre>
          )}
        </div>
      )}
    </SettingsSection>
  );
}
