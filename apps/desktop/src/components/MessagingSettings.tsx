import { useEffect, useState } from "react";
import { agentTools, type McpClientRow, type MessagingPreferences } from "../agentToolsApi";
import { useI18n } from "../i18n";
import "./AgentToolsPanel.css";

const LIMITS = [3, 5, 10, 20, 50] as const;

interface SettingsProps {
  onNotice?: (text: string) => void;
  showClientSetup?: boolean;
}

export function MessagingSettings({onNotice, showClientSetup = true}: SettingsProps) {
  const {t} = useI18n();
  const [prefs, setPrefs] = useState<MessagingPreferences | null>(null);
  const [busy, setBusy] = useState(false);
  const [folders, setFolders] = useState("");

  useEffect(() => {
    void agentTools.preferences().then((saved) => {
      setPrefs(saved);
      setFolders(saved.startFolders.join("\n"));
    }).catch((err) => onNotice?.(String(err)));
  }, [onNotice]);

  const save = (partial: Partial<MessagingPreferences>) => {
    setBusy(true);
    // The saved preferences are read again first: the per-client delivery
    // route choices live in the same file and are written from a client's
    // page, so a copy taken when this panel opened would take them away.
    void agentTools.preferences()
      .then((fresh) => agentTools.updatePreferences({...fresh, ...partial}))
      .then((saved) => {
        setPrefs(saved);
        if (partial.startFolders !== undefined) setFolders(saved.startFolders.join("\n"));
      }).catch((err) => onNotice?.(String(err))).finally(() => setBusy(false));
  };

  if (!prefs) return null;
  const patch = (partial: Partial<MessagingPreferences>) => save(partial);

  return (
    <div className="agent-tools-preferences">
      <label className="agent-tools-row">
        <strong>{t("tools.agent_messages")}</strong>
        <input type="checkbox" role="switch" className="agent-tools-switch" checked={prefs.enabled} disabled={busy} onChange={(event) => patch({enabled: event.target.checked})} />
      </label>
      <label className="agent-tools-row">
        <span>{t("tools.as_user")}</span>
        <input type="checkbox" role="switch" className="agent-tools-switch" checked={prefs.asUser} disabled={busy} onChange={(event) => patch({asUser: event.target.checked})} />
      </label>
      <label className="agent-tools-row">
        {t("tools.replies")}
        <select aria-label={t("tools.replies")} value={prefs.replies} disabled={busy}
          className="agent-tools-field"
          onChange={(event) => patch({replies: event.target.value as MessagingPreferences["replies"]})}>
          <option value="never">{t("tools.replies_never")}</option>
          <option value="whenNeeded">{t("tools.replies_needed")}</option>
          <option value="always">{t("tools.replies_always")}</option>
        </select>
      </label>
      <label className="agent-tools-row">
        <span>{t("tools.steer_on_own")}</span>
        <input type="checkbox" role="switch" className="agent-tools-switch" checked={prefs.steerOnOwn} disabled={busy} onChange={(event) => patch({steerOnOwn: event.target.checked})} />
      </label>
      <label className="agent-tools-row">
        {t("tools.pass_limit")}
        <select aria-label={t("tools.pass_limit")} value={prefs.limit ?? "none"} disabled={busy}
          className="agent-tools-field"
          onChange={(event) => patch({limit: event.target.value === "none" ? null : Number(event.target.value)})}>
          {LIMITS.map((limit) => <option key={limit} value={limit}>{limit}</option>)}
          <option value="none">{t("tools.pass_unlimited")}</option>
        </select>
      </label>
      <label className="agent-tools-row">
        {t("tools.claude_messages")}
        <input type="checkbox" role="switch" className="agent-tools-switch" checked={prefs.claudeMessages} disabled={busy} onChange={(event) => patch({claudeMessages: event.target.checked})} />
      </label>
      <label className="agent-tools-row">
        {t("tools.deepseek_messages")}
        <input type="checkbox" role="switch" className="agent-tools-switch" checked={prefs.deepseekMessages} disabled={busy} onChange={(event) => patch({deepseekMessages: event.target.checked})} />
      </label>
      <label className="agent-tools-row">
        {t("tools.kimi_desktop_delivery")}
        <input type="checkbox" role="switch" className="agent-tools-switch" checked={prefs.kimiDesktopDelivery}
          disabled={busy} onChange={(event) => patch({kimiDesktopDelivery: event.target.checked})} />
      </label>
      <label className="agent-tools-row">
        <span>{t("tools.antigravity_delivery")}</span>
        <input type="checkbox" role="switch" className="agent-tools-switch" checked={prefs.antigravityDelivery}
          disabled={busy} onChange={(event) => patch({antigravityDelivery: event.target.checked})} />
      </label>
      <span className="agent-tools-help">{t("tools.antigravity_delivery_hint")}</span>
      <label className="agent-tools-form">
        <strong>{t("tools.start_folders")}</strong>
        <span className="agent-tools-help">{t("tools.start_folders_hint")}</span>
        <textarea className="agent-tools-field agent-tools-textarea" value={folders}
          rows={3} disabled={busy} onChange={(event) => setFolders(event.target.value)} />
      </label>
      <button type="button" className="agent-tools-button" disabled={busy || folders === prefs.startFolders.join("\n")}
        onClick={() => patch({startFolders: folders.split(/\r?\n/).map((folder) => folder.trim()).filter(Boolean)})}>
        {t("tools.save_folders")}
      </button>
      {showClientSetup && <McpClientSettings onNotice={onNotice} />}
    </div>
  );
}

export function McpClientSettings({onNotice}: Pick<SettingsProps, "onNotice">) {
  const {t} = useI18n();
  const [clients, setClients] = useState<McpClientRow[] | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let active = true;
    void agentTools.mcpClients("status").then((status) => {
      if (active) setClients(status.clients);
    }).catch((error) => {
      if (active) onNotice?.(String(error));
    });
    return () => { active = false; };
  }, [onNotice]);

  const sortedClients = clients
    ? [...clients].sort((a, b) => {
        const rank = (row: McpClientRow) => (row.installed ? 0 : row.available ? 1 : 2);
        return rank(a) - rank(b);
      })
    : null;

  return (
    <div className="agent-tools-client-list">
      {sortedClients?.map((client) => (
        <div key={client.id} className="agent-tools-row">
          <div className="agent-tools-client">
            <span className="agent-tools-client-dot" data-ready={client.installed} aria-hidden="true" />
            <div>
              <div>{client.name}</div>
              <div className="agent-tools-help">
                {t(client.installed ? "tools.mcp_registered" : client.available ? "clients.state_needs_config" : "clients.presence_not_installed")}
              </div>
            </div>
          </div>
          <button type="button" disabled={busy || (!client.available && !client.installed)}
            className="agent-tools-button"
            aria-label={t(client.installed ? "tools.mcp_remove" : "tools.mcp_install", {name: client.name})}
            onClick={() => {
              setBusy(true);
              void agentTools.mcpClients(client.installed ? "remove" : "install", client.id).then((status) => {
                setClients(status.clients);
                onNotice?.(t(client.installed ? "tools.mcp_removed" : "tools.mcp_installed", {name: client.name}));
              }).catch((err) => onNotice?.(String(err))).finally(() => setBusy(false));
            }}>
            {t(client.installed ? "tools.action_remove" : "tools.action_install")}
          </button>
        </div>
      ))}
    </div>
  );
}
