import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Copy, Network, X } from "lucide-react";
import { agentTools, type AgentToolStatus, type CaptureDraft } from "../agentToolsApi";
import { api } from "../api";
import { useI18n } from "../i18n";
import { InspectorComposer } from "./InspectorComposer";

export const toolButton = "inline-flex items-center justify-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1.5 text-xs text-slate-100 hover:bg-slate-700 disabled:opacity-40";
const section = "rounded-xl border border-slate-800 bg-slate-900/80 p-3 space-y-2";

export function AgentToolsButton() {
  const {t} = useI18n();
  const [open, setOpen] = useState(false);
  const [capture, setCapture] = useState<CaptureDraft | null>(null);
  const loadCapture = () => agentTools.inspectorDraft().then(setCapture).catch(() => {});

  useEffect(() => {
    const listener = agentTools.onInspector(() => {
      void loadCapture();
      setOpen(true);
    });
    return () => { void listener.then((off) => off()).catch(() => {}); };
  }, []);

  const toggle = () => {
    if (!open) void loadCapture();
    setOpen(!open);
  };
  return (
    <>
      <button type="button" data-drawer-activate onClick={toggle} title={t("tools.title")} aria-label={t("tools.title")}
        className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-100">
        <Network className="h-3.5 w-3.5" />
      </button>
      {open && createPortal(
        <AgentToolsPanel capture={capture} onClose={() => { setOpen(false); setCapture(null); }} />,
        document.body,
      )}
    </>
  );
}

function AgentToolsPanel({capture, onClose}: {capture: CaptureDraft | null; onClose: () => void}) {
  const {t} = useI18n();
  const [status, setStatus] = useState<AgentToolStatus | null>(null);
  const [design, setDesign] = useState(false);
  const [client, setClient] = useState("codex");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const [clipboardWatch, setClipboardWatch] = useState(false);
  const [clipboardShortcut, setClipboardShortcut] = useState<string | null>(null);
  const dialog = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const modal = dialog.current;
    modal?.showModal();
    void agentTools.status().then(setStatus, (err) => setNotice(String(err)));
    void agentTools.design().then((state) => setDesign(state.enabled), (err) => setNotice(String(err)));
    void api.getSnapshot().then((snapshot) => {
      setClipboardWatch(snapshot.config.clipboard_watch);
      const binding = snapshot.hotkeys.find(({action}) => action === "capture_clipboard");
      if (binding?.registered) setClipboardShortcut(binding.shortcut);
    }).catch(() => {});
    return () => modal?.close();
  }, []);

  const act = async (job: () => Promise<void>) => {
    setBusy(true);
    setNotice("");
    try { await job(); } catch (err) { setNotice(String(err)); } finally { setBusy(false); }
  };

  const copy = async (text: string) => {
    await navigator.clipboard.writeText(text);
    setNotice(t("tools.copied"));
  };

  const copyMcp = async () => {
    if (!status?.command) return;
    const args = [...status.args, "--client", client];
    if (client === "codex") {
      await copy(`[mcp_servers.agent-hud]\ncommand = ${JSON.stringify(status.command)}\nargs = ${JSON.stringify(args)}\n`);
      return;
    }
    const config = client === "opencode"
      ? {mcp: {"agent-hud": {type: "local", command: [status.command, ...args], enabled: true}}}
      : {mcpServers: {"agent-hud": {command: status.command, args}}};
    await copy(JSON.stringify(config, null, 2));
  };

  return (
    <dialog ref={dialog}
      className="fixed inset-1 m-0 h-auto w-auto max-h-none max-w-none overflow-hidden rounded-2xl border border-slate-700 bg-slate-950 text-slate-100 shadow-2xl open:flex open:flex-col"
      aria-label={t("tools.title")} onCancel={(event) => { event.preventDefault(); onClose(); }}>
      <header className="flex items-center justify-between border-b border-slate-800 px-3 py-2">
        <h2 className="text-sm font-semibold">{t("tools.title")}</h2>
        <button type="button" onClick={onClose} aria-label={t("drawer.close")} className="rounded-lg p-1.5 hover:bg-slate-800">
          <X className="h-4 w-4" />
        </button>
      </header>
      <div className="hud-scroll min-h-0 flex-1 space-y-3 overflow-auto p-3">
        <InspectorComposer capture={capture} />
        <section className={section}>
          <label className="flex items-center justify-between gap-2 text-xs">
            {t("tools.clipboard_watch")}
            <input type="checkbox" checked={clipboardWatch} disabled={busy} onChange={(event) => {
              const enabled = event.target.checked;
              void act(async () => {
                await agentTools.setClipboardWatch(enabled);
                setClipboardWatch(enabled);
              });
            }} />
          </label>
          <button type="button" className={toolButton} disabled={busy}
            onClick={() => void act(() => agentTools.captureClipboard())}>
            {t("tools.clipboard_capture")}{clipboardShortcut && ` (${clipboardShortcut})`}
          </button>
        </section>
        <section className={section}>
          <label className="flex items-center justify-between gap-2 text-xs">
            {t("tools.agent_messages")}
            <input type="checkbox" checked={status?.enabled ?? false} disabled={busy || !status}
              onChange={(event) => void act(async () => setStatus(await agentTools.enableMessaging(event.target.checked)))} />
          </label>
          <label className="flex items-center justify-between gap-2 text-xs">
            {t("tools.agent_design")}
            <input type="checkbox" checked={design} disabled={busy}
              onChange={(event) => void act(async () => setDesign((await agentTools.enableDesign(event.target.checked)).enabled))} />
          </label>
          <p className="text-[11px] text-slate-400">{t(status?.running ? "tools.server_ready" : "tools.server_waiting")}</p>
          <div className="flex flex-wrap items-center gap-2">
            <select value={client} aria-label={t("tools.client")} onChange={(e) => setClient(e.target.value)}
              className="rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs">
              {["codex", "claude", "antigravity", "cursor", "workbuddy", "codebuddy", "deepseek", "trae", "zcode", "qoder", "kimi", "opencode", "pi"]
                .map((name) => <option key={name} value={name}>{name}</option>)}
            </select>
            <button type="button" disabled={!status?.command || busy} onClick={() => void act(copyMcp)} className={toolButton}>
              <Copy className="h-3.5 w-3.5" />{t("tools.copy_mcp")}
            </button>
            {client === "claude" && (
              <button type="button" disabled={busy} onClick={() => void act(async () => {
                await agentTools.prepareClaude();
                setNotice(t("tools.claude_plugin_ready", {path: status?.claudePluginDir ?? ""}));
              })} className={toolButton}>{t("tools.claude_plugin")}</button>
            )}
            {["deepseek", "pi", "opencode"].includes(client) && (
              <button type="button" disabled={busy} onClick={() => void act(async () => {
                const addon = await agentTools.prepareDeliveryAddon(client);
                await navigator.clipboard.writeText(JSON.stringify(addon, null, 2));
                setNotice(t("tools.delivery_addon_ready"));
              })} className={toolButton}>{t("tools.delivery_addon")}</button>
            )}
          </div>
        </section>
        <section className={section}>
          <h3 className="text-xs font-semibold">{t("tools.browser")}</h3>
          <p className="text-[11px] text-slate-400">{t("tools.browser_help")}</p>
          <button type="button" disabled={busy} className={toolButton} onClick={() => void act(async () => {
            const {endpoint, token} = await agentTools.inspectorInfo();
            if (!endpoint) { setNotice(t("tools.server_waiting")); return; }
            await copy(`${endpoint}\n${token}`);
          })}><Copy className="h-3.5 w-3.5" />{t("tools.copy_inspector")}</button>
        </section>
        {notice && <p className="break-words text-xs text-sky-200" role="status">{notice}</p>}
      </div>
    </dialog>
  );
}
