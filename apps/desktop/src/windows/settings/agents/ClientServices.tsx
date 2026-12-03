import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { agentTools, type McpClientRow } from "../../../agentToolsApi";
import { useI18n } from "../../../i18n";
import { SettingsRow, SettingsSection } from "../settingsShared";
import type { ClientCard } from "./clientModel";

type MessageState = "ready" | "off" | "unsupported" | "needs_config" | "read_failed";

interface Services {
  messages: MessageState;
  atStop: boolean;
  mcpId: string | null;
}

export function ClientServices({ card, onToast }: { card: ClientCard; onToast: (text: string) => void }) {
  const { t } = useI18n();
  const [service, setService] = useState<Services | null>(null);
  const [tools, setTools] = useState<McpClientRow[]>([]);
  const [busy, setBusy] = useState(false);
  const [toolsReadFailed, setToolsReadFailed] = useState(false);
  useEffect(() => {
    let active = true;
    void invoke<Services>("client_services", { id: card.id }).then((result) => {
      if (active) setService(result);
    }).catch(() => {
      if (active) setService({ messages: "read_failed", atStop: false, mcpId: null });
    });
    void agentTools.mcpClients("status").then(({ clients }) => {
      if (active) setTools(clients);
    }).catch(() => {
      if (active) setToolsReadFailed(true);
    });
    return () => { active = false; };
  }, [card.id, card.enabled]);

  const mcp = tools.find((tool) => tool.id === service?.mcpId);
  const mcpState = toolsReadFailed ? "read_failed"
    : !service ? "unverified"
      : !service.mcpId ? "unsupported"
        : mcp?.installed ? "ready" : "needs_config";
  const change = async () => {
    if (!mcp || busy) return;
    setBusy(true);
    try {
      const status = await agentTools.mcpClients(mcp.installed ? "remove" : "install", mcp.id);
      setTools(status.clients);
    } catch (err) {
      onToast(String(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <SettingsSection title={t("tools.title")}>
      <SettingsRow title={t("clients.feature_messages")} subtitle={service?.atStop ? t("clients.messages_at_stop") : undefined}>
        {t("clients.state_" + (service?.messages ?? "unverified"))}
      </SettingsRow>
      <SettingsRow title={t("clients.feature_tools")} subtitle={t("clients.state_" + mcpState)}>
        {mcp && (mcp.available || mcp.installed) && (
          <button type="button" disabled={busy} onClick={() => void change()}>
            {t(mcp.installed ? "tools.mcp_remove" : "tools.mcp_install", { name: mcp.name })}
          </button>
        )}
      </SettingsRow>
    </SettingsSection>
  );
}
