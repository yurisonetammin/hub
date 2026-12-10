import { useState } from "react";
import { ChevronLeft, RefreshCw } from "lucide-react";
import { AgentIcon } from "../../../components/AgentBadge";
import { BotMark } from "../../../components/BotMark";
import { useI18n } from "../../../i18n";
import type { HudSnapshotEx } from "../../../screenTypes";
import type { HookConfigStatus } from "../../../types";
import { ClientServices } from "./ClientServices";
import { ClientCapabilities } from "./ClientCapabilities";
import { ClientDeliveryRoutes } from "./ClientDeliveryRoutes";
import { useClientDiagnostics } from "./clientDiagnostics";
import { AgentHookCard } from "./AgentHookCard";
import { ClientInstallSection } from "./ClientInstallSection";
import { ClientQuotaPane } from "./ClientQuotaPane";
import type { ClientCard, ClientFeature } from "./clientModel";
import {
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
  const [page, setPage] = useState<"messages" | "quota">("messages");
  // Every backend answer about this client beside its card: the host's own
  // message state, the diagnosed components and the delivery routes.
  const diagnostics = useClientDiagnostics(card, onToast);
  const capabilityInput = {
    service: diagnostics.service,
    mcpId: diagnostics.mcpId,
    tools: diagnostics.mcp?.tools ?? null,
    channel: diagnostics.mcp?.messages ?? null,
    readFailed: diagnostics.readFailed,
    routes: diagnostics.routes,
  };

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
          <div className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>{card.legacy ? t("clients.legacy") : card.id}</div>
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

      <div role="group" aria-label={t("clients.detail_pages")} className="inline-flex gap-1 rounded-lg border p-1"
        style={{borderColor: "var(--hud-border)"}}>
        {(["messages", "quota"] as const).map((item) => (
          <button key={item} type="button" aria-pressed={page === item}
            onClick={() => setPage(item)} className="rounded-md px-3 py-1.5 text-xs font-medium cursor-pointer"
            style={page === item ? {background: "var(--hud-card)", color: "var(--hud-accent)"} : undefined}>
            {t(`clients.page_${item}`)}
          </button>
        ))}
      </div>

      {page === "messages" ? (
        <div id="client-page-messages" className="space-y-5">
          <ClientCapabilities card={card} input={capabilityInput} />
          <ClientDeliveryRoutes diagnostics={diagnostics} />
          <ClientInstallSection key={`${card.id}-install`} card={card} onToast={onToast} />
          <ClientServices diagnostics={diagnostics} />
          {hookConfig && (
            <AgentHookCard agent={card.agent} hookConfig={hookConfig} onRefreshDiagnostics={onRefreshDiagnostics} onToast={onToast} />
          )}
        </div>
      ) : (
        <ClientQuotaPane key={card.id} card={card} snapshot={snapshot}
          quotaHint={describe(t, card.features.find((feature) => feature.id === "quota"))} onToast={onToast} />
      )}

    </div>
  );
}

function describe(t: (key: string) => string, feature?: ClientFeature | null): string | undefined {
  if (!feature?.reason) return undefined;
  const key = `clients.reason_${feature.reason}`;
  const text = t(key);
  return text === key ? feature.reason : text;
}
