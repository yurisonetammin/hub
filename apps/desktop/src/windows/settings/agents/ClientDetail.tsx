import { useEffect, useState } from "react";
import { ChevronLeft, ExternalLink, RefreshCw } from "lucide-react";
import { api } from "../../../api";
import { AgentIcon } from "../../../components/AgentBadge";
import { AccountQuotaSection } from "../../../components/AccountQuotaSection";
import { BotMark } from "../../../components/BotMark";
import { useI18n } from "../../../i18n";
import type { HudSnapshotEx } from "../../../screenTypes";
import type { HookConfigStatus, SessionUsageRef } from "../../../types";
import { ClientServices } from "./ClientServices";
import { AgentHookCard } from "./AgentHookCard";
import { WEB_SIGN_IN_AGENTS } from "./agentGroups";
import type { ClientCard, ClientFeature } from "./clientModel";
import {
  SettingsRow,
  SettingsSection,
  SettingsStatusPill,
  SettingsSwitchRow,
} from "../settingsShared";

export function ClientDetail({
  card,
  snapshot,
  hookConfig,
  onBack,
  onPatch,
  onRefresh,
  onRefreshDiagnostics,
  onToast,
}: {
  card: ClientCard;
  snapshot: HudSnapshotEx;
  hookConfig?: HookConfigStatus;
  onBack: () => void;
  onPatch: (id: string, patch: Record<string, boolean>) => Promise<void>;
  onRefresh: (id: string) => Promise<void>;
  onRefreshDiagnostics: () => Promise<void>;
  onToast: (msg: string) => void;
}) {
  const { t } = useI18n();
  const [busy, setBusy] = useState(false);
  const [usage, setUsage] = useState<SessionUsageRef[]>([]);
  const accounts = (snapshot.accounts ?? []).filter((account) => card.account_ids.includes(account.id));

  useEffect(() => {
    let alive = true;
    setUsage([]);
    void api.ledgerSessionUsage(8, card.id).then((rows) => {
      if (alive) setUsage(rows);
    }).catch(() => {
      if (alive) setUsage([]);
    });
    return () => {
      alive = false;
    };
  }, [card.id]);

  const toggle = async (feature: ClientFeature, next: boolean) => {
    const key = feature.id === "notify" ? "notify_done" : feature.id === "auto_approve" ? "auto_approve" : feature.id;
    setBusy(true);
    try {
      await onPatch(card.id, { [key]: next });
    } catch (err) {
      onToast(String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-5">
      <button type="button" onClick={onBack} className="inline-flex items-center gap-1 text-[12px] font-medium cursor-pointer" style={{ color: "var(--hud-accent)" }}>
        <ChevronLeft className="h-3.5 w-3.5" />
        {t("clients.back")}
      </button>
      <div className="flex items-center gap-3 px-1">
        <AgentIcon agent={card.agent} size={28} />
        <BotMark agent={card.agent} mark={card.id} status="idle" size={36} enabled />
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-[15px] font-semibold" style={{ color: "var(--hud-text)" }}>{card.label}</h2>
          <div className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>{card.id}</div>
        </div>
        <SettingsStatusPill tone={card.presence === "open" ? "green" : card.presence === "not_installed" ? "neutral" : "amber"}>
          {t(`clients.presence_${card.presence}`)}
        </SettingsStatusPill>
        <button
          type="button"
          disabled={busy || card.refresh === "running"}
          onClick={() => {
            setBusy(true);
            void onRefresh(card.id).catch((err) => onToast(String(err))).finally(() => setBusy(false));
          }}
          className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] cursor-pointer disabled:opacity-50"
          style={{ borderColor: "var(--hud-border)", color: "var(--hud-text)" }}
        >
          <RefreshCw className={`h-3 w-3 ${card.refresh === "running" ? "animate-spin" : ""}`} />
          {t(card.refresh === "running" ? "clients.refreshing" : "clients.refresh")}
        </button>
      </div>

      <SettingsSection title={t("clients.section_controls")}>
        {card.features.filter((feature) => feature.id !== "tools" && feature.id !== "quota").map((feature) => (
          <SettingsSwitchRow
            key={feature.id}
            label={t(`clients.feature_${feature.id}`)}
            description={describe(t, feature)}
            checked={Boolean(feature.value)}
            disabled={!feature.operable || busy}
            onChange={(next) => void toggle(feature, next)}
          />
        ))}
      </SettingsSection>

      <ClientServices key={card.id} card={card} onToast={onToast} />
      {hookConfig && (
        <AgentHookCard agent={card.agent} hookConfig={hookConfig} onRefreshDiagnostics={onRefreshDiagnostics} onToast={onToast} />
      )}

      <SettingsSection title={t("clients.feature_quota")}>
        {card.merged && <SettingsRow title={t("clients.merged")} subtitle={card.merge_peers.join(", ")} />}
        {accounts.length === 0 && (
          <SettingsRow title={t("clients.quota_empty")} subtitle={describe(t, card.features.find((feature) => feature.id === "quota"))} />
        )}
        {(accounts.length > 0 || WEB_SIGN_IN_AGENTS.has(card.agent)) && (
          <div className="px-3.5 py-2">
            <AccountQuotaSection key={card.id} accounts={accounts} analytics={snapshot.account_analytics} onToast={onToast} clientAgent={card.agent} />
          </div>
        )}
        {card.launch_path && (
          <div className="px-3.5 pb-3">
            <button type="button" className="inline-flex items-center gap-1 text-[12px] cursor-pointer" style={{ color: "var(--hud-accent)" }} onClick={() => void api.openClient(card.id).catch((err) => onToast(String(err)))}>
              <ExternalLink className="h-3 w-3" />
              {t("clients.launch")}
            </button>
          </div>
        )}
      </SettingsSection>

      <SettingsSection
        title={t("clients.usage")}
        action={
          <button type="button" className="text-[11px] cursor-pointer" style={{ color: "var(--hud-accent)" }} onClick={() => void api.openStatisticsWindow("sessions")}>
            {t("clients.open_stats")}
          </button>
        }
      >
        {usage.length === 0 ? (
          <SettingsRow title={t("clients.usage_empty")} subtitle={card.id.endsWith("desktop") || card.id.includes("-") ? undefined : t("clients.unknown_source")} />
        ) : usage.slice(0, 8).map((row) => (
          <SettingsRow
            key={row.session_id}
            title={row.title || row.session_id}
            subtitle={row.total_tokens > 0 ? `${row.total_tokens} tok` : t("clients.usage_missing_tokens")}
          />
        ))}
      </SettingsSection>
    </div>
  );
}

function describe(t: (key: string) => string, feature?: ClientFeature | null): string | undefined {
  if (!feature?.reason) return undefined;
  const key = `clients.reason_${feature.reason}`;
  const text = t(key);
  return text === key ? feature.reason : text;
}
