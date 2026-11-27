import { useCallback, useEffect, useRef, useState, type ClipboardEvent } from "react";
import { Clipboard, RefreshCw, Send, X } from "lucide-react";
import { agentTools, type AgentToolSession, type CaptureDraft, type MessageReceipt } from "../agentToolsApi";
import { useI18n } from "../i18n";

const inputClass = "w-full rounded-lg border border-slate-700 bg-slate-950 p-2 text-xs text-slate-100";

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

export function InspectorComposer({capture}: {capture: CaptureDraft | null}) {
  const {t} = useI18n();
  const [sessions, setSessions] = useState<AgentToolSession[]>([]);
  const [messages, setMessages] = useState<MessageReceipt[]>([]);
  const [to, setTo] = useState("");
  const [text, setText] = useState("");
  const [image, setImage] = useState<string | null>(null);
  const [draftId, setDraftId] = useState<string | null>(null);
  const currentCapture = useRef<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");

  const refresh = useCallback(() => {
    void agentTools.sessions().then(({sessions}) => setSessions(sessions)).catch((err) => setNotice(String(err)));
    void agentTools.messages().then(setMessages).catch((err) => setNotice(String(err)));
  }, []);

  useEffect(() => {
    const listener = agentTools.onFlight(refresh);
    refresh();
    return () => { void listener.then((off) => off()).catch(() => {}); };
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

  const send = async () => {
    setBusy(true);
    setNotice("");
    try {
      const receipt = await agentTools.sendInspector(to, text, image, draftId);
      setNotice([t(`tools.receipt_${receipt.state}`), receipt.reason].filter(Boolean).join(" · "));
      if (receipt.state !== "failed" && currentCapture.current === draftId) clear();
      refresh();
    } catch (err) {
      setNotice(String(err));
    } finally {
      setBusy(false);
    }
  };

  const selected = sessions.find((row) => row.id === to);
  return (
    <section className="rounded-xl border border-slate-800 bg-slate-900/80 p-3">
      <div className="mb-2 flex items-center justify-between">
        <h3 className="flex items-center gap-1.5 text-xs font-semibold">
          <Clipboard className="h-3.5 w-3.5 text-sky-300" />{t("tools.inspector")}
        </h3>
        <button type="button" onClick={refresh} aria-label={t("tools.refresh")} title={t("tools.refresh")}
          className="rounded p-1.5 text-slate-400 hover:bg-slate-800">
          <RefreshCw className="h-3.5 w-3.5" />
        </button>
      </div>
      <form className="space-y-2" onSubmit={(event) => {event.preventDefault(); void send();}}>
        <select className={inputClass} aria-label={t("tools.target")} value={selected?.id ?? ""}
          disabled={busy} onChange={(event) => setTo(event.target.value)} required>
          <option value="">{t("tools.target")}</option>
          {sessions.map((session) => (
            <option key={session.id} value={session.id} disabled={session.reachable === false}
              title={session.reason ?? undefined}>{session.client} · {session.title}
              {session.reachable === false ? ` (${t("tools.unreachable")})` : ""}</option>
          ))}
        </select>
        <textarea className={`${inputClass} min-h-20 resize-y select-text`} aria-label={t("tools.input")}
          placeholder={t("tools.input")} value={text} onChange={(event) => setText(event.target.value)}
          onPaste={onPaste} disabled={busy} maxLength={24_000} />
        {image && (
          <div className="relative overflow-hidden rounded-lg border border-slate-700">
            <img className="max-h-36 w-full object-contain" src={`data:image/png;base64,${image}`} alt={t("tools.attachment")} />
            <button type="button" disabled={busy} onClick={() => setImage(null)} aria-label={t("tools.remove_image")}
              className="absolute right-1 top-1 rounded bg-slate-950 p-1"><X className="h-3.5 w-3.5" /></button>
          </div>
        )}
        <div className="flex justify-end gap-2">
          {(draftId || text || image) && <button type="button" disabled={busy} onClick={() => void discard()}
            className="rounded-lg px-2.5 py-1.5 text-xs text-slate-300 hover:bg-slate-800">{t("tools.discard")}</button>}
          <button type="submit" disabled={busy || !selected || selected.reachable === false || (!text.trim() && !image)}
            className="inline-flex items-center gap-1.5 rounded-lg bg-sky-300 px-2.5 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-40">
            <Send className="h-3.5 w-3.5" />{t(busy ? "tools.sending" : "tools.send")}
          </button>
        </div>
      </form>
      {notice && <p className="mt-2 break-words text-[11px] text-sky-200" role="status">{notice}</p>}
      {messages.length > 0 && (
        <details className="mt-2 text-[11px] text-slate-300">
          <summary className="cursor-pointer">{t("tools.history", {n: messages.length})}</summary>
          <ul className="mt-1 max-h-36 space-y-1 overflow-auto hud-scroll">
            {messages.map((message) => (
              <li key={message.id} title={message.reason ?? message.id} className="break-words rounded bg-slate-950 px-2 py-1">
                {new Date(message.atMs).toLocaleTimeString()} · {message.client} · {t(`tools.receipt_${message.state}`)}
              </li>
            ))}
          </ul>
        </details>
      )}
    </section>
  );
}
