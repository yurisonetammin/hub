import { useEffect, useState } from "react";
import { ExternalLink } from "lucide-react";
import { api } from "../../../api";
import { AccountQuotaSection } from "../../../components/AccountQuotaSection";
import { useI18n } from "../../../i18n";
import type { HudSnapshotEx } from "../../../screenTypes";
import type { AntigravityQuotaEngine, SessionUsageRef } from "../../../types";
import { WEB_SIGN_IN_AGENTS } from "./agentGroups";
import type { ClientCard } from "./clientModel";
import { SettingsRow, SettingsSection } from "../settingsShared";

interface Props {
  card: ClientCard;
  snapshot: HudSnapshotEx;
  quotaHint?: string;
  onToast: (message: string) => void;
}

export function ClientQuotaPane({card, snapshot, quotaHint, onToast}: Props) {
  const {t} = useI18n();
  const [usage, setUsage] = useState<SessionUsageRef[]>([]);
  const [changingEngine, setChangingEngine] = useState(false);
  const relaySettings = snapshot.config.relay_settings ?? {};
  const agentsByHost = new Map((snapshot.account_analytics?.relays ?? []).map((relay) => [relay.host, relay.agents]));
  const accounts = (snapshot.accounts ?? []).flatMap((account) => {
    if (card.account_ids.includes(account.id)) return [account];
    if (!account.id.startsWith("relay:")) return [];
    const host = account.id.slice("relay:".length);
    const profile = relaySettings[host];
    const linked = profile?.linked_account_id && card.account_ids.includes(profile.linked_account_id);
    if (!linked && !agentsByHost.get(host)?.includes(card.agent)) return [];
    return [{...account, account_label: profile?.display_name || account.account_label || host}];
  });
  const setEngine = async (engine: AntigravityQuotaEngine) => {
    setChangingEngine(true);
    try {
      await api.setAntigravityQuotaEngine(engine);
    } catch (error) {
      onToast(t("quota.toast_fail", {err: String(error)}));
    } finally {
      setChangingEngine(false);
    }
  };
  useEffect(() => {
    let alive = true;
    void api.ledgerSessionUsage(8, card.id).then((rows) => {
      if (alive) setUsage(rows);
    }).catch(() => {
      if (alive) setUsage([]);
    });
    return () => { alive = false; };
  }, [card.id]);

  return (
    <div id="client-page-quota" className="space-y-5">
      <SettingsSection title={t("clients.feature_quota")}>
        {card.agent === "antigravity" && (
          <SettingsRow title={t("quota.antigravity_source")} subtitle={t("quota.antigravity_source_shared")}>
            <select aria-label={t("quota.antigravity_source")} disabled={changingEngine}
              className="rounded-md border px-2 py-1 text-xs" style={{background: "var(--hud-card)", borderColor: "var(--hud-border)"}}
              value={snapshot.config.antigravity_quota_engine ?? "status_line"}
              onChange={(event) => void setEngine(event.target.value as AntigravityQuotaEngine)}>
              {(["status_line", "language_server", "cli_usage"] as const).map((source) => (
                <option key={source} value={source}>{t(`quota.antigravity_source_${source}`)}</option>
              ))}
            </select>
          </SettingsRow>
        )}
        {card.merged && <SettingsRow title={t("clients.merged")} subtitle={card.merge_peers.join(", ")} />}
        {accounts.length === 0 && (
          <SettingsRow title={t("clients.quota_empty")} subtitle={quotaHint} />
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
