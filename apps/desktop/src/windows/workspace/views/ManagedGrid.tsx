import { listen } from "@tauri-apps/api/event";
import { useEffect, useState, type FormEvent } from "react";
import { useI18n } from "../../../i18n";
import { applyConversation, useEventCursor, type WorkspaceEvent } from "../workspaceEvents";
import { MarkdownContent } from "../chat/MarkdownContent";
import { ToolCallCard } from "../chat/ToolCallCard";
import type { ApprovalCard } from "../chat/InteractionCard";
import { stageAction } from "../workspaceApi";

interface Message { id: number; key?: string; role: string; text: string; kind?: string }
interface Conversation { id: string; name: string; status: string; engine: string; messages: Message[]; approval?: ApprovalCard; eventSeq?: number }

export function ManagedGrid({ ids, layout, onFocus }: { ids: string[]; layout: number; onFocus?: (id: string) => void }) {
  return <div className="wb-watch" data-layout={String(layout)}>
    {ids.map(id => <Watch key={id} id={id} onFocus={onFocus} />)}
  </div>;
}

function Watch({ id, onFocus }: { id: string; onFocus?: (id: string) => void }) {
  const { t } = useI18n();
  const [chat, setChat] = useState<Conversation>();
  const [reply, setReply] = useState("");
  const [busy, setBusy] = useState(false);
  const cursor = useEventCursor();
  const refresh = () => stageAction<Conversation>("managed", "snapshot", { chat: id }).then(setChat).catch(() => setChat(undefined));
  useEffect(() => {
    let live = true;
    const apply = (event: WorkspaceEvent) => setChat(current => current ? applyConversation(current, event) : current);
    void stageAction<Conversation>("managed", "snapshot", { chat: id }).then(result => {
      if (live) cursor.noteSnapshot(result.eventSeq, () => setChat(result), apply);
    }).catch(() => { if (live) setChat(undefined); });
    const events = listen<WorkspaceEvent>("workspace://event", event => { if (live) cursor.deliver(event.payload, apply); });
    return () => { live = false; void events.then(off => off()).catch(() => {}); };
  }, [id]);
  const send = (event: FormEvent) => {
    event.preventDefault();
    if (!reply.trim() || !chat) return;
    const running = ["running", "approval", "stopping"].includes(chat.status);
    setBusy(true);
    void stageAction("managed", running ? "queue" : "send", { chat: id, request: crypto.randomUUID(), text: reply })
      .then(() => { setReply(""); return refresh(); })
      .finally(() => setBusy(false));
  };
  const decide = (accept: boolean) => {
    if (!chat?.approval) return;
    setBusy(true);
    void stageAction("managed", "approval", { chat: id, token: chat.approval.token, accept }).then(refresh).finally(() => setBusy(false));
  };
  if (!chat) return <article className="wb-card"><small>{t("workspace.managed")}</small></article>;
  return <article className="wb-card">
    <strong>{chat.name}</strong>
    <small>{t(`workspace.managed_${chat.status}`)}</small>
    {onFocus && <button type="button" onClick={() => onFocus(id)}>{t("workspace.grid_focus")}</button>}
    {chat.messages.slice(-8).map(message => <div key={message.key ?? message.id}>
      {message.role === "tool" || message.kind === "tool" ? <ToolCallCard text={message.text} /> : message.role === "thinking" || message.kind === "thinking"
        ? <details><summary>{t("workspace.thinking")}</summary><MarkdownContent text={message.text} /></details>
        : <MarkdownContent text={message.text} />}
    </div>)}
    {chat.approval && <div className="wb-actions">
      <p>{chat.approval.description}</p>
      {chat.approval.allow !== false && <button type="button" disabled={busy} onClick={() => decide(true)}>{t("workspace.managed_allow")}</button>}
      <button type="button" disabled={busy} onClick={() => decide(false)}>{t("workspace.managed_deny")}</button>
    </div>}
    <form className="wb-stage-form" onSubmit={send}>
      <input aria-label={t("workspace.grid_send")} value={reply} onChange={event => setReply(event.target.value)} />
      <button disabled={busy || !reply.trim()}>{t("workspace.grid_send")}</button>
    </form>
  </article>;
}
