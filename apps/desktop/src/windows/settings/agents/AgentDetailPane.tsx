import { useState } from "react";
import { ChevronLeft, ExternalLink, RefreshCw } from "lucide-react";
import { api } from "../../../api";
import { AgentIcon, accountProviderLabel, getAgentMeta } from "../../../components/AgentBadge";
import { QuotaWindowMeter } from "../../../components/QuotaWindowMeter";
import { useI18n } from "../../../i18n";
import { formatQuantity } from "../../../quota";
import type { HudSnapshotEx } from "../../../screenTypes";
import type { AgentKind, HookConfigStatus } from "../../../types";
import { AllowRulesSection } from "../AllowRulesSection";
import {
  SettingsRow,
  SettingsSection,
  SettingsStatusPill,
  pickText,
} from "../settingsShared";
import { WEB_SIGN_IN_AGENTS } from "./agentGroups";
import { AgentHookCard } from "./AgentHookCard";

interface Props {
  agent: AgentKind;
  snapshot: HudSnapshotEx;
  hookConfig?: HookConfigStatus;
  onBack: () => void;
  onRefreshDiagnostics: () => Promise<void>;
  onToast: (msg: string) => void;
}

function fmtBalance(balance: number, currency: string | null): string {
  const cur = (currency ?? "").trim().toUpperCase();
  if (cur === "USD" || cur === "$") return `$${balance.toFixed(2)}`;
  if (cur === "CNY" || cur === "RMB" || cur === "¥") return `¥${balance.toFixed(2)}`;
  return cur ? `${formatQuantity(balance)} ${cur}` : formatQuantity(balance);
}

export function AgentDetailPane({
  agent,
  snapshot,
  hookConfig,
  onBack,
  onRefreshDiagnostics,
  onToast,
}: Props) {
  const { t, resolvedLang } = useI18n();
  const meta = getAgentMeta(agent);
  const accounts = (snapshot.accounts ?? []).filter((a) => a.agent === agent);
  const showRemaining = snapshot.config.quota_display === "remaining";
  const now = Date.now();
  const [refreshingQuota, setRefreshingQuota] = useState(false);

  const canWebSignIn = WEB_SIGN_IN_AGENTS.has(agent);

  const handleRefreshQuota = async () => {
    if (refreshingQuota) return;
    setRefreshingQuota(true);
    try {
      const snap = await api.refreshAccountQuotas();
      onToast(
        t("quota.toast_refreshed", {
          count: snap.accounts.filter((a) => !a.id.startsWith("relay:")).length,
        }),
      );
    } catch (err) {
      onToast(t("quota.toast_fail", { err: String(err) }));
    } finally {
      setRefreshingQuota(false);
    }
  };

  const handleSignIn = async () => {
    try {
      await api.openAccountSignIn(agent);
    } catch (err) {
      onToast(t("quota.sign_in_error", { err: String(err) }));
    }
  };

  return (
    <div className="space-y-5">
      <div className="space-y-2.5">
        <button
          type="button"
          onClick={onBack}
          className="inline-flex items-center gap-1 text-[12px] font-medium transition hover:underline cursor-pointer"
          style={{ color: "var(--hud-accent)" }}
        >
          <ChevronLeft className="h-3.5 w-3.5" />
          <span>
            {pickText(resolvedLang, {
              zh: `返回 ${t("settings.sidebar_agents")}`,
              en: `Back to ${t("settings.sidebar_agents")}`,
              ja: `${t("settings.sidebar_agents")}に戻る`,
            })}
          </span>
        </button>

        <div className="flex items-center gap-3 px-1">
          <div
            className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl border"
            style={{
              backgroundColor: "var(--hud-card)",
              borderColor: "var(--hud-card-border)",
            }}
          >
            <AgentIcon agent={agent} size={22} />
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2">
              <h2
                className="text-[15px] font-semibold"
                style={{ color: "var(--hud-text)" }}
              >
                {meta.label}
              </h2>
              {hookConfig?.installed && (
                <SettingsStatusPill tone={hookConfig.stale_path ? "amber" : "green"}>
                  {t(hookConfig.stale_path ? "hooks.stale_path" : "hooks.installed")}
                </SettingsStatusPill>
              )}
            </div>
            <div className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
              {meta.family} · {agent}
            </div>
          </div>
        </div>
      </div>

      {/* Account & Quota Section */}
      <SettingsSection
        title={t("quota.title")}
        action={
          <div className="flex items-center gap-1.5">
            {canWebSignIn && (
              <button
                type="button"
                onClick={() => void handleSignIn()}
                className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] cursor-pointer"
                style={{
                  borderColor: "var(--hud-border)",
                  backgroundColor: "var(--hud-card)",
                  color: "var(--hud-text)",
                }}
              >
                <ExternalLink className="h-3 w-3" />
                {t("quota.sign_in_web")}
              </button>
            )}
            <button
              type="button"
              disabled={refreshingQuota}
              onClick={() => void handleRefreshQuota()}
              className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] disabled:opacity-50 cursor-pointer"
              style={{
                borderColor: "var(--hud-border)",
                backgroundColor: "var(--hud-card)",
                color: "var(--hud-text-secondary)",
              }}
            >
              <RefreshCw className={`h-3 w-3 ${refreshingQuota ? "animate-spin" : ""}`} />
              {t(refreshingQuota ? "quota.refreshing" : "quota.refresh")}
            </button>
          </div>
        }
      >
        {accounts.length === 0 ? (
          <SettingsRow
            title={pickText(resolvedLang, {
              zh: "暂未检测到该智能体的官方账户凭据",
              en: "No official account credentials detected yet",
              ja: "このエージェントの公式アカウントは未検出です",
            })}
            subtitle={
              canWebSignIn
                ? t(
                    agent === "cursor"
                      ? "quota.sign_in_cursor_note"
                      : "quota.sign_in_desktop_note",
                  )
                : undefined
            }
          />
        ) : (
          accounts.map((acc) => {
            const detail = snapshot.account_analytics?.accounts[acc.id];
            return (
              <div key={acc.id} className="px-3.5 py-3 space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span
                        className="truncate text-[13px] font-medium"
                        style={{ color: "var(--hud-text)" }}
                      >
                        {acc.account_label ?? accountProviderLabel(acc.agent, acc.provider)}
                      </span>
                      {acc.plan && (
                        <SettingsStatusPill tone="blue">{acc.plan}</SettingsStatusPill>
                      )}
                    </div>
                    {acc.note && (
                      <div
                        className="mt-0.5 text-[11px]"
                        style={{ color: "var(--hud-text-muted)" }}
                      >
                        {acc.note}
                      </div>
                    )}
                  </div>
                  {acc.balance != null && (
                    <span
                      className="hud-tabular text-[13px] font-semibold"
                      style={{ color: "var(--hud-mint)" }}
                    >
                      {fmtBalance(acc.balance, acc.balance_currency)}
                    </span>
                  )}
                </div>

                {acc.windows.length > 0 && (
                  <div className="space-y-1.5">
                    {acc.windows.map((win, idx) => (
                      <QuotaWindowMeter
                        key={`${win.label}-${idx}`}
                        window={win}
                        outlook={detail?.windows[idx]}
                        showRemaining={showRemaining}
                        now={now}
                      />
                    ))}
                  </div>
                )}
              </div>
            );
          })
        )}
      </SettingsSection>

      <AgentHookCard
        agent={agent}
        hookConfig={hookConfig}
        onRefreshDiagnostics={onRefreshDiagnostics}
        onToast={onToast}
      />

      <AllowRulesSection snapshot={snapshot} onToast={onToast} showSafeToggle />
    </div>
  );
}
