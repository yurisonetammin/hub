import { useEffect, useState } from "react";
import { agentTools, type McpClientRow, type MessagingPreferences } from "../agentToolsApi";
import { useI18n } from "../i18n";

const LIMITS = [3, 5, 10, 20, 50] as const;

export function MessagingSettings({onNotice}: {onNotice?: (text: string) => void}) {
  const {t} = useI18n();
  const [prefs, setPrefs] = useState<MessagingPreferences | null>(null);
  const [clients, setClients] = useState<McpClientRow[]>([]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void agentTools.preferences().then(setPrefs).catch((err) => onNotice?.(String(err)));
    void agentTools.mcpClients("status").then((status) => setClients(status.clients)).catch(() => {});
  }, [onNotice]);

  const save = (next: MessagingPreferences) => {
    setBusy(true);
    void agentTools.updatePreferences(next).then((saved) => {
      setPrefs(saved);
    }).catch((err) => onNotice?.(String(err))).finally(() => setBusy(false));
  };

  if (!prefs) return null;
  const patch = (partial: Partial<MessagingPreferences>) => save({...prefs, ...partial});

  return (
    <div className="space-y-2 text-xs">
      <label className="flex items-center justify-between gap-2">
        {t("tools.agent_messages")}
        <input type="checkbox" checked={prefs.enabled} disabled={busy} onChange={(event) => patch({enabled: event.target.checked})} />
      </label>
      <label className="flex items-center justify-between gap-2">
        <span className="flex items-center gap-1.5">
          {t("tools.as_user")}
          <em className="rounded bg-amber-500/20 px-1.5 py-0.5 text-[10px] not-italic text-amber-200">{t("tools.as_user_warn")}</em>
        </span>
        <input type="checkbox" checked={prefs.asUser} disabled={busy} onChange={(event) => patch({asUser: event.target.checked})} />
      </label>
      <label className="flex items-center justify-between gap-2">
        {t("tools.replies")}
        <select aria-label={t("tools.replies")} value={prefs.replies} disabled={busy}
          className="rounded-lg border border-slate-700 bg-slate-950 px-2 py-1"
          onChange={(event) => patch({replies: event.target.value as MessagingPreferences["replies"]})}>
          <option value="never">{t("tools.replies_never")}</option>
          <option value="whenNeeded">{t("tools.replies_needed")}</option>
          <option value="always">{t("tools.replies_always")}</option>
        </select>
      </label>
      <label className="flex items-center justify-between gap-2">
        <span className="flex items-center gap-1.5">
          {t("tools.steer_on_own")}
          <em className="rounded bg-rose-500/20 px-1.5 py-0.5 text-[10px] not-italic text-rose-200">{t("tools.steer_on_own_warn")}</em>
        </span>
        <input type="checkbox" checked={prefs.steerOnOwn} disabled={busy} onChange={(event) => patch({steerOnOwn: event.target.checked})} />
      </label>
      <label className="flex items-center justify-between gap-2">
        {t("tools.pass_limit")}
        <select aria-label={t("tools.pass_limit")} value={prefs.limit ?? "none"} disabled={busy}
          className="rounded-lg border border-slate-700 bg-slate-950 px-2 py-1"
          onChange={(event) => patch({limit: event.target.value === "none" ? null : Number(event.target.value)})}>
          {LIMITS.map((limit) => <option key={limit} value={limit}>{limit}</option>)}
          <option value="none">{t("tools.pass_unlimited")}</option>
        </select>
      </label>
      <label className="flex items-center justify-between gap-2">
        {t("tools.claude_messages")}
        <input type="checkbox" checked={prefs.claudeMessages} disabled={busy} onChange={(event) => patch({claudeMessages: event.target.checked})} />
      </label>
      <label className="flex items-center justify-between gap-2">
        {t("tools.deepseek_messages")}
        <input type="checkbox" checked={prefs.deepseekMessages} disabled={busy} onChange={(event) => patch({deepseekMessages: event.target.checked})} />
      </label>
      <div className="flex flex-wrap gap-1.5 pt-1">
        {clients.map((client) => (
          <button key={client.id} type="button" disabled={busy || !client.available}
            className="rounded-lg border border-slate-700 px-2 py-1 text-[11px] hover:bg-slate-800 disabled:opacity-40"
            onClick={() => {
              setBusy(true);
              void agentTools.mcpClients(client.installed ? "remove" : "install", client.id).then((status) => {
                setClients(status.clients);
                onNotice?.(t(client.installed ? "tools.mcp_removed" : "tools.mcp_installed", {name: client.name}));
              }).catch((err) => onNotice?.(String(err))).finally(() => setBusy(false));
            }}>
            {t(client.installed ? "tools.mcp_remove" : "tools.mcp_install", {name: client.name})}
          </button>
        ))}
      </div>
    </div>
  );
}
