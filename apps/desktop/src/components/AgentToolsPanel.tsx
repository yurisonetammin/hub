import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { createPortal } from "react-dom";
import { Clipboard, Copy, FolderOpen, Link2, Network, Send, Settings2, X } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { agentTools, type AgentToolStatus, type CaptureDraft } from "../agentToolsApi";
import { api } from "../api";
import { useI18n } from "../i18n";
import { InspectorComposer } from "./InspectorComposer";
import { McpClientSettings, MessagingSettings } from "./MessagingSettings";
import { formatMcpSnippet, MANUAL_MCP_CLIENTS } from "../mcpTemplates";
import "./AgentToolsPanel.css";

const tabs = [
  { id: "compose", icon: Send, label: "tools.tab_compose" },
  { id: "preferences", icon: Settings2, label: "tools.tab_preferences" },
  { id: "mcp", icon: Link2, label: "tools.tab_mcp" },
] as const;

type ToolsTab = (typeof tabs)[number]["id"];

export function AgentToolsButton() {
  const {t} = useI18n();
  const trigger = useRef<HTMLButtonElement>(null);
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
      <button ref={trigger} type="button" data-drawer-activate onClick={toggle} title={t("tools.title")} aria-label={t("tools.title")}
        className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-100">
        <Network className="h-3.5 w-3.5" />
      </button>
      {open && createPortal(
        <AgentToolsPanel trigger={trigger} capture={capture} onClose={() => { setOpen(false); setCapture(null); }} />,
        document.body,
      )}
    </>
  );
}

function AgentToolsPanel({trigger, capture, onClose}: {
  trigger: RefObject<HTMLButtonElement | null>;
  capture: CaptureDraft | null;
  onClose: () => void;
}) {
  const {t} = useI18n();
  const [tab, setTab] = useState<ToolsTab>("compose");
  const [status, setStatus] = useState<AgentToolStatus | null>(null);
  const [design, setDesign] = useState(false);
  const [client, setClient] = useState("codex");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const [clipboardWatch, setClipboardWatch] = useState(false);
  const [clipboardShortcut, setClipboardShortcut] = useState<string | null>(null);
  const dialog = useRef<HTMLDialogElement>(null);

  useLayoutEffect(() => {
    const modal = dialog.current;
    if (!modal) return;
    const drawer = trigger.current?.closest("[data-hud-region]");
    const fit = () => {
      if (!drawer) return;
      const rect = drawer.getBoundingClientRect();
      // The native canvas covers the display. Keep the dialog inside the drawer
      // whose bounds already receive clicks from Windows.
      const gap = 6;
      modal.style.inset = [
        Math.max(0, rect.top + gap),
        Math.max(0, window.innerWidth - rect.right + gap),
        Math.max(0, window.innerHeight - rect.bottom + gap),
        Math.max(0, rect.left + gap),
      ].map((edge) => edge + "px").join(" ");
    };

    fit();
    modal.showModal();
    const resize = new ResizeObserver(fit);
    if (drawer) resize.observe(drawer);
    window.addEventListener("resize", fit);
    return () => {
      resize.disconnect();
      window.removeEventListener("resize", fit);
      modal.close();
    };
  }, [trigger]);

  useEffect(() => {
    void agentTools.status().then(setStatus, (err) => setNotice(String(err)));
    void agentTools.design().then((state) => setDesign(state.enabled), (err) => setNotice(String(err)));
    void api.getSnapshot().then((snapshot) => {
      setClipboardWatch(snapshot.config.clipboard_watch);
      const binding = snapshot.hotkeys.find(({action}) => action === "capture_clipboard");
      if (binding?.registered) setClipboardShortcut(binding.shortcut);
    }).catch(() => {});
  }, []);

  const captureId = capture?.id;
  useEffect(() => {
    if (captureId) setTab("compose");
  }, [captureId]);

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
    await copy(formatMcpSnippet(client, status.command, status.args));
  };

  return (
    <dialog
      ref={dialog}
      data-hud-region
      className="agent-tools-dialog"
      aria-label={t("tools.title")}
      onCancel={(event) => { event.preventDefault(); onClose(); }}
    >
      <header className="agent-tools-header">
        <span className="agent-tools-emblem" aria-hidden="true"><Network size={20} /></span>
        <h2>{t("tools.title")}</h2>
        <button type="button" title={t("workspace.title")} aria-label={t("workspace.title")} className="agent-tools-icon-button"
          onClick={() => void act(() => invoke<void>("open_workspace_window"))}><FolderOpen size={16} /></button>
        <span
          className="agent-tools-service"
          data-ready={status?.running === true}
          title={t(status?.running ? "tools.server_ready" : "tools.server_waiting")}
        >
          <span aria-hidden="true" />
          {t(status?.running ? "tools.mcp_online" : status ? "tools.mcp_offline" : "tools.mcp_checking")}
        </span>
        <button type="button" onClick={onClose} aria-label={t("drawer.close")} className="agent-tools-icon-button">
          <X size={17} />
        </button>
      </header>

      <nav className="agent-tools-tabs" aria-label={t("tools.title")}>
        {tabs.map(({id, icon: Icon, label}) => (
          <button
            key={id}
            type="button"
            aria-pressed={tab === id}
            aria-controls={`agent-tools-${id}`}
            onClick={() => { setTab(id); setNotice(""); }}
          >
            <Icon size={15} aria-hidden="true" />
            {t(label)}
          </button>
        ))}
      </nav>

      <div className="agent-tools-body hud-scroll">
        <div id="agent-tools-compose" className="agent-tools-stack" hidden={tab !== "compose"}>
          <InspectorComposer capture={capture} />
          <section className="agent-tools-card">
            <h3 className="agent-tools-heading"><Clipboard size={15} aria-hidden="true" />{t("tools.clipboard_title")}</h3>
            <label className="agent-tools-row">
              <span>{t("tools.clipboard_watch")}</span>
              <input type="checkbox" role="switch" className="agent-tools-switch" checked={clipboardWatch} disabled={busy} onChange={(event) => {
                const enabled = event.target.checked;
                void act(async () => {
                  await agentTools.setClipboardWatch(enabled);
                  setClipboardWatch(enabled);
                });
              }} />
            </label>
            <div className="agent-tools-actions">
              <button type="button" className="agent-tools-button" disabled={busy}
                onClick={() => void act(() => agentTools.captureClipboard())}>
                {t("tools.clipboard_capture")}
                {clipboardShortcut && <kbd>{clipboardShortcut}</kbd>}
              </button>
            </div>
          </section>
        </div>

        <div id="agent-tools-preferences" className="agent-tools-stack" hidden={tab !== "preferences"}>
          <section className="agent-tools-card">
            <h3 className="agent-tools-heading">{t("tools.tab_preferences")}</h3>
            <MessagingSettings onNotice={setNotice} showClientSetup={false} />
            <label className="agent-tools-row">
              <span>{t("tools.agent_design")}</span>
              <input type="checkbox" role="switch" className="agent-tools-switch" checked={design} disabled={busy}
                onChange={(event) => {
                  const enabled = event.target.checked;
                  void act(async () => setDesign((await agentTools.enableDesign(enabled)).enabled));
                }} />
            </label>
          </section>
        </div>

        <div id="agent-tools-mcp" className="agent-tools-stack" hidden={tab !== "mcp"}>
          <section className="agent-tools-card">
            <h3 className="agent-tools-heading">{t("tools.mcp_setup_title")}</h3>
            <McpClientSettings onNotice={setNotice} />
          </section>
          <section className="agent-tools-card">
            <h3 className="agent-tools-heading">{t("tools.mcp_manual_title")}</h3>
            <div className="agent-tools-config">
              <select value={client} aria-label={t("tools.client")} onChange={(e) => setClient(e.target.value)} className="agent-tools-field">
                {MANUAL_MCP_CLIENTS.map((name) => <option key={name} value={name}>{name}</option>)}
              </select>
              <button type="button" disabled={!status?.command || busy} onClick={() => void act(copyMcp)} className="agent-tools-button">
                <Copy size={14} aria-hidden="true" />{t("tools.copy_mcp")}
              </button>
            </div>
            {(client === "claude" || ["deepseek", "pi", "oh-my-pi", "step-code", "opencode", "kilo", "mimo-code", "cline", "roo-code"].includes(client)) && (
              <button type="button" disabled={busy} className="agent-tools-button"
                onClick={() => void act(async () => {
                  if (client === "claude") {
                    await agentTools.prepareClaude();
                    setNotice(t("tools.claude_plugin_ready", {path: status?.claudePluginDir ?? ""}));
                  } else {
                    const addon = await agentTools.prepareDeliveryAddon(client);
                    await navigator.clipboard.writeText(JSON.stringify(addon, null, 2));
                    setNotice(t("tools.delivery_addon_ready"));
                  }
                })}>
                {t(client === "claude" ? "tools.claude_plugin" : "tools.delivery_addon")}
              </button>
            )}
            {["cline", "roo-code", "kilo"].includes(client) && (
              <button type="button" disabled={busy} className="agent-tools-button"
                onClick={() => void act(async () => {
                  const res = await agentTools.installVscodeBridge();
                  setNotice(t("tools.vscode_bridge_ready", {path: String(res.extensionDir ?? "")}));
                })}>
                {t("tools.vscode_bridge_install")}
              </button>
            )}
          </section>
          <section className="agent-tools-card">
            <h3 className="agent-tools-heading">{t("tools.browser")}</h3>
            <p className="agent-tools-help">{t("tools.browser_help")}</p>
            <button type="button" disabled={busy} className="agent-tools-button" onClick={() => void act(async () => {
              const {endpoint, token} = await agentTools.inspectorInfo();
              if (!endpoint) { setNotice(t("tools.server_waiting")); return; }
              await copy(`${endpoint}\n${token}`);
            })}><Copy size={14} aria-hidden="true" />{t("tools.copy_inspector")}</button>
          </section>
        </div>
      </div>
      {notice && <p className="agent-tools-notice" role="status">{notice}</p>}
    </dialog>
  );
}
