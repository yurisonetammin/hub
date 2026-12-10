import { useCallback, useEffect, useRef, useState, type ClipboardEvent } from "react";
import { Clipboard, RefreshCw, Send, Square, X } from "lucide-react";
import { agentTools, type AgentToolSession, type CaptureDraft, type MessageReceipt } from "../agentToolsApi";
import { useI18n } from "../i18n";
import { invoke } from "@tauri-apps/api/core";

async function readClipboardImage(file: File): Promise<string> {
  const bitmap = await createImageBitmap(file);
  const scale = Math.min(1, 1536 / Math.max(bitmap.width, bitmap.height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(bitmap.width * scale));
  canvas.height = Math.max(1, Math.round(bitmap.height * scale));
  const context = canvas.getContext("2d");
  if (!context) throw new Error("Canvas is unavailable");
  context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  bitmap.close();
  const base64 = canvas.toDataURL("image/png").split(",")[1];
  if (!base64 || base64.length > 5_592_408) throw new Error("The image exceeds 4 MB");
  return base64;
}

type ComposerSession = AgentToolSession & {status?: string};

/** What `list_sessions` offers a start, as the backend answers it. */
interface StartOffer {
  folders: string[];
  withoutFolder: boolean;
  app: boolean;
  /** Absent where the channel that starts the session takes no level. */
  permissions?: {id: string; name: string}[];
}

interface Listed {
  sessions: ComposerSession[];
  startFolders: Record<string, StartOffer>;
  kimiCode?: {desktopDelivery: boolean; desktopServer: boolean | null};
}

const EMPTY: Listed = {sessions: [], startFolders: {}};

/** A start carries its own request id, so a retry asks for the same session
 * instead of a second one. It is kept for as long as the request is. */
function requestId(): string {
  return `hud-${crypto.randomUUID().replace(/-/g, "")}`;
}

export function InspectorComposer({capture}: {capture: CaptureDraft | null}) {
  const {t} = useI18n();
  const [listed, setListed] = useState<Listed>(EMPTY);
  const [messages, setMessages] = useState<MessageReceipt[]>([]);
  const [target, setTarget] = useState("");
  const [folder, setFolder] = useState("");
  const [permission, setPermission] = useState("");
  const [text, setText] = useState("");
  const [image, setImage] = useState<string | null>(null);
  const [draftId, setDraftId] = useState<string | null>(null);
  const currentCapture = useRef<string | null>(null);
  const attempt = useRef<{key: string; id: string} | null>(null);
  const stopAttempt = useRef<{key: string; id: string} | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");

  const refresh = useCallback(() => {
    void agentTools.sessions().then((data) => setListed(data as unknown as Listed)).catch((err) => setNotice(String(err)));
    void agentTools.messages().then(setMessages).catch((err) => setNotice(String(err)));
  }, []);

  useEffect(() => {
    const listener = agentTools.onFlight(refresh);
    refresh();
    const poll = window.setInterval(() => {
      void agentTools.messages().then(setMessages).catch(() => {});
    }, 3_000);
    return () => {
      window.clearInterval(poll);
      void listener.then((off) => off()).catch(() => {});
    };
  }, [refresh]);

  useEffect(() => {
    currentCapture.current = capture?.id ?? null;
    if (capture) {
      setDraftId(capture.id);
      setText(capture.text);
      setImage(capture.image);
      setNotice("");
    }
  }, [capture]);

  const onPaste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const file = Array.from(event.clipboardData.files).find((file) => file.type.startsWith("image/"));
    if (!file) return;
    event.preventDefault();
    void readClipboardImage(file).then(setImage).catch((err) => setNotice(String(err)));
  };

  const clear = () => {
    currentCapture.current = null;
    setDraftId(null);
    setText("");
    setImage(null);
  };

  const discard = async () => {
    try {
      if (draftId) await agentTools.discardInspector(draftId);
      clear();
      setNotice("");
    } catch (err) {
      setNotice(String(err));
    }
  };

  const starts = Object.entries(listed.startFolders);
  const starting = target.startsWith("n:");
  const client = target.slice(2);
  const offer = starting ? listed.startFolders[client] : undefined;
  const selected = starting ? undefined : listed.sessions.find((row) => `s:${row.id}` === target);
  const projectName = (session: AgentToolSession) => session.projectName
    ?? t(session.projectless ? "tools.target_projectless" : "tools.target_project_unknown");
  const runningTurn = selected?.stop?.turn;
  const waiting = selected?.status === "waiting_approval" ? "tools.awaiting_approval"
    : selected?.status === "waiting_input" ? "tools.awaiting_input" : "";
  const kimiOff = listed.kimiCode?.desktopDelivery === true && listed.kimiCode.desktopServer === false;

  const send = async () => {
    setBusy(true);
    setNotice("");
    const key = `${draftId ?? ""}|${target}|${folder}|${permission}|${text.trim()}`;
    if (attempt.current?.key !== key) attempt.current = {key, id: requestId()};
    const to = starting
      ? JSON.stringify({kind: "new", client, folder: folder || null, permission: permission || null, requestId: attempt.current.id})
      : selected?.id ?? "";
    try {
      const receipt = await agentTools.sendInspector(to, text, image, draftId);
      setNotice([t(`tools.receipt_${receipt.state}`), receipt.reason].filter(Boolean).join(" · "));
      // An uncertain start keeps its request id, so sending again asks for
      // the same session and returns the receipt the first attempt saved.
      if (!["failed", "uncertain"].includes(String(receipt.state)) && currentCapture.current === draftId) clear();
      refresh();
    } catch (err) {
      setNotice(String(err));
    } finally {
      setBusy(false);
    }
  };

  const withdraw = async (id: string) => {
    setBusy(true);
    try {
      const receipt = await agentTools.withdraw(id);
      setNotice(t(`tools.receipt_${receipt.state}`));
    } catch (err) {
      setNotice(String(err));
    } finally {
      refresh();
      setBusy(false);
    }
  };

  const stop = async (session: string, turn: string) => {
    const key = JSON.stringify([session, turn]);
    if (stopAttempt.current?.key !== key) stopAttempt.current = {key, id: requestId()};
    setBusy(true);
    try {
      const receipt = await agentTools.stopTurn(session, turn, stopAttempt.current.id);
      setNotice([t(`tools.receipt_${receipt.state}`), receipt.reason].filter(Boolean).join(" · "));
      if (receipt.state === "failed") stopAttempt.current = null;
    } catch (err) {
      setNotice(String(err));
    } finally {
      refresh();
      setBusy(false);
    }
  };
  return (
    <section className="agent-tools-card agent-tools-compose">
      <div className="agent-tools-compose-heading">
        <h3 className="agent-tools-heading">
          <Clipboard size={16} aria-hidden="true" />{t("tools.inspector")}
        </h3>
        <button type="button" onClick={refresh} aria-label={t("tools.refresh")} title={t("tools.refresh")}
          className="agent-tools-icon-button">
          <RefreshCw className="h-3.5 w-3.5" />
        </button>
      </div>
      <form className="agent-tools-form" onSubmit={(event) => {event.preventDefault(); void send();}}>
        <select className="agent-tools-field" aria-label={t("tools.target")} value={target}
          disabled={busy} onChange={(event) => {setTarget(event.target.value); setFolder(""); setPermission("");}} required>
          <option value="">{t("tools.target")}</option>
          {listed.sessions.length > 0 && (
            <optgroup label={t("tools.target_sessions")}>
              {listed.sessions.map((session) => (
                <option key={session.id} value={`s:${session.id}`} disabled={session.reachable === false && !session.stop}
                  title={session.reason ?? undefined}>{session.title} · {projectName(session)} · {session.client}
                  {session.reachable === false ? ` (${t("tools.unreachable")})` : ""}</option>
              ))}
            </optgroup>
          )}
          {starts.length > 0 && (
            <optgroup label={t("tools.target_new")}>
              {starts.map(([id, row]) => (
                <option key={id} value={`n:${id}`}>{id}{row.app ? ` (${t("tools.starts_in_app")})` : ""}
                  {id.startsWith("kimi") ? ` · ${t("tools.kimi_experimental")}` : ""}</option>
              ))}
            </optgroup>
          )}
        </select>
        {selected && <p className="agent-tools-help break-words">{selected.title} · {projectName(selected)}</p>}
        {offer && (
          <select className="agent-tools-field" aria-label={t("tools.new_folder")} value={folder}
            disabled={busy} onChange={(event) => setFolder(event.target.value)}>
            {offer.withoutFolder && <option value="">{t("tools.new_isolated")}</option>}
            {offer.folders.map((path) => <option key={path} value={path}>{path}</option>)}
          </select>
        )}
        {offer?.permissions && offer.permissions.length > 0 && (
          <select className="agent-tools-field" aria-label={t("tools.permission")} value={permission}
            disabled={busy} onChange={(event) => setPermission(event.target.value)}>
            <option value="">{t("tools.permission_default")}</option>
            {offer.permissions.map((level) => <option key={level.id} value={level.id}>{level.name}</option>)}
          </select>
        )}
        <textarea className="agent-tools-field agent-tools-textarea" aria-label={t("tools.input")}
          placeholder={t("tools.input")} value={text} onChange={(event) => setText(event.target.value)}
          onPaste={onPaste} disabled={busy} maxLength={24_000} />
        {image && (
          <div className="agent-tools-attachment">
            <img className="max-h-36 w-full object-contain" src={`data:image/png;base64,${image}`} alt={t("tools.attachment")} />
            <button type="button" disabled={busy} onClick={() => setImage(null)} aria-label={t("tools.remove_image")}
              className="agent-tools-icon-button absolute right-1 top-1"><X className="h-3.5 w-3.5" /></button>
          </div>
        )}
        {waiting && <p className="agent-tools-help">{t(waiting)}</p>}
        {kimiOff && <p className="agent-tools-help">{t("tools.kimi_server_off")}</p>}
        <div className="agent-tools-actions agent-tools-actions-end">
          {selected && runningTurn && <button type="button" disabled={busy}
            onClick={() => void stop(selected.id, runningTurn)} className="agent-tools-button">
            <Square size={14} aria-hidden="true" />{t("tools.stop_turn")}
          </button>}
          {(draftId || text || image) && <button type="button" disabled={busy} onClick={() => void discard()}
            className="agent-tools-button">{t("tools.discard")}</button>}
          <button type="submit" disabled={busy || (!selected && !offer) || selected?.reachable === false || (!text.trim() && !image)}
            className="agent-tools-button agent-tools-primary">
            <Send className="h-3.5 w-3.5" />{t(busy ? "tools.sending" : starting ? "tools.start" : "tools.send")}
          </button>
        </div>
      </form>
      {notice && <p className="agent-tools-feedback" role="status">{notice}</p>}
      {messages.length > 0 && (
        <details className="agent-tools-history"
          open={messages.some((row) => row.canWithdraw) || ["queued", "failed", "uncertain"].includes(messages[0].state) || undefined}>
          <summary className="cursor-pointer">{t("tools.history", {n: messages.length})}</summary>
          <ul className="hud-scroll">
            {messages.map((message) => (
              <li key={message.id} className="agent-tools-history-entry">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span>{new Date(message.atMs).toLocaleTimeString()} · {message.client} · {t(`tools.receipt_${message.state}`)}</span>
                  {message.canWithdraw && (
                    <button type="button" className="agent-tools-button" disabled={busy} onClick={() => void withdraw(message.id)}>
                      {t("tools.withdraw")}
                    </button>
                  )}
                </div>
                {message.workspaceTask && <button type="button" className="agent-tools-button"
                  onClick={() => void invoke("open_workspace_window", {task: message.workspaceTask}).catch(err => setNotice(String(err)))}>
                  {t("workspace.title")}
                </button>}
                {message.reason && <div className="agent-tools-help">{message.reason}</div>}
              </li>
            ))}
          </ul>
        </details>
      )}
    </section>
  );
}
