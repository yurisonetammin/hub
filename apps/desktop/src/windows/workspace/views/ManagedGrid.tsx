import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { useI18n } from "../../../i18n";
import { applyConversation, useEventCursor, type WorkspaceEvent } from "../workspaceEvents";
import { MarkdownContent } from "../chat/MarkdownContent";
import { ToolCallCard } from "../chat/ToolCallCard";
import { stageAction } from "../workspaceApi";

interface Message { id: number; key?: string; role: string; text: string; kind?: string }
interface Conversation { id: string; name: string; status: string; engine: string; messages: Message[]; eventSeq?: number }

export function ManagedGrid({ ids, layout }: { ids: string[]; layout: number }) {
  return <div className="wb-watch" data-layout={String(layout)}>
    {ids.map(id => <Watch key={id} id={id} />)}
  </div>;
}

function Watch({ id }: { id: string }) {
  const { t } = useI18n();
  const [chat, setChat] = useState<Conversation>();
  const cursor = useEventCursor();
  useEffect(() => {
    let live = true;
    const apply = (event: WorkspaceEvent) => setChat(current => current ? applyConversation(current, event) : current);
    void stageAction<Conversation>("managed", "snapshot", { chat: id }).then(result => {
      if (live) cursor.noteSnapshot(result.eventSeq, () => setChat(result), apply);
    }).catch(() => { if (live) setChat(undefined); });
    const events = listen<WorkspaceEvent>("workspace://event", event => { if (live) cursor.deliver(event.payload, apply); });
    return () => { live = false; void events.then(off => off()).catch(() => {}); };
  }, [id]);
  if (!chat) return <article className="wb-card"><small>{t("workspace.managed")}</small></article>;
  return <article className="wb-card">
    <strong>{chat.name}</strong>
    <small>{t(`workspace.managed_${chat.status}`)}</small>
    {chat.messages.slice(-8).map(message => <div key={message.key ?? message.id}>
      {message.role === "tool" || message.kind === "tool" ? <ToolCallCard text={message.text} /> : message.role === "thinking" || message.kind === "thinking"
        ? <details><summary>{t("workspace.thinking")}</summary><MarkdownContent text={message.text} /></details>
        : <MarkdownContent text={message.text} />}
    </div>)}
  </article>;
}
