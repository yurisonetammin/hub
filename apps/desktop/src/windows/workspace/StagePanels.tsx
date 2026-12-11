import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState, type FormEvent } from "react";
import { applyConversation, useEventCursor, type WorkspaceEvent } from "./workspaceEvents";
import { ArrowUp, Plus, Square } from "lucide-react";
import { useI18n } from "../../i18n";
import { ComposerAssist } from "./chat/ComposerAssist";
import { MarkdownContent } from "./chat/MarkdownContent";
import { InteractionCard, type ApprovalCard } from "./chat/InteractionCard";
import { ToolCallCard } from "./chat/ToolCallCard";
import { HandoffDialog } from "./HandoffDialog";
import { ManagedCreateForm } from "./ManagedCreateForm";
import { ManagedGrid } from "./views/ManagedGrid";
import { clearStashedImages, stageAction, useDraft } from "./workspaceApi";

export { stageAction };

interface Chat { id: string; name: string; native?: string; cwd: string; status: string; engine: string }
interface Message { id: number; key?: string; role: string; text: string; kind?: string }
interface Queued { id: string; text: string }
interface Usage { known?: boolean; costUsd?: number }
interface Conversation extends Chat { messages: Message[]; approval?: ApprovalCard; detail?: string; queued?: Queued[]; eventSeq?: number; usage?: Usage }
export const engineName = (engine?: string | null) => engine === "claude-code" ? "Claude Code" : engine || "Codex";

export function ManagedPanel({ room, selected, select }: { room: string; selected: string; select: (id: string) => void }) {
  const { t } = useI18n();
  const [list, setList] = useState<Chat[]>([]);
  const [chat, setChat] = useState<Conversation>();
  const [creating, setCreating] = useState(false);
  const [handoff, setHandoff] = useState(false);
  const [layout, setLayout] = useState<1 | 2 | 4>(1);
  const draftKey = `agent-hud-workspace-draft:chat:${selected || room}`;
  const [draft, setDraft] = useDraft(draftKey);
  const images = useRef<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const request = useRef<{ text: string; id: string } | null>(null);
  const feed = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  const revision = useRef(0);
  const cursor = useEventCursor();
  const applyLive = (event: WorkspaceEvent) => {
    setChat(current => current ? applyConversation(current, event) : current);
    if (event.type === "chat_state" && event.status && event.chat) {
      setList(rows => rows.map(item => item.id === event.chat ? { ...item, status: event.status ?? item.status } : item));
    }
  };
  const adoptChat = (result: Conversation) => cursor.noteSnapshot(result.eventSeq, () => setChat(result), applyLive);
  const current = chat?.id === selected ? chat : undefined;
  const running = ["running", "approval", "stopping"].includes(current?.status ?? "");

  useEffect(() => {
    let live = true;
    const refresh = () => {
      const start = revision.current;
      void stageAction<Chat[]>("managed", "list", { room }).then(result => { if (live && start === revision.current) setList(result); })
        .catch(reason => { if (live && start === revision.current) setError(String(reason)); });
    };
    refresh();
    return () => { live = false; };
  }, [room]);

  useEffect(() => {
    if (!selected) return;
    let live = true;
    atEnd.current = true;
    const refresh = () => {
      const start = revision.current;
      void stageAction<Conversation>("managed", "snapshot", { chat: selected }).then(result => {
        if (live && start === revision.current) cursor.noteSnapshot(result.eventSeq, () => setChat(result), applyLive);
      }).catch(reason => { if (live && start === revision.current) setError(String(reason)); });
    };
    refresh();
    const events = listen<WorkspaceEvent>("workspace://event", event => { if (live) cursor.deliver(event.payload, applyLive); });
    const timer = window.setInterval(() => { if (live && document.hasFocus()) refresh(); }, 30_000);
    return () => { live = false; window.clearInterval(timer); void events.then(off => off()).catch(() => {}); };
  }, [selected]);

  useEffect(() => { if (feed.current && atEnd.current) feed.current.scrollTop = feed.current.scrollHeight; }, [current?.messages]);

  async function run(job: () => Promise<void>) {
    revision.current += 1;
    setBusy(true);
    setError("");
    try { await job(); } catch (reason) { setError(String(reason)); } finally { revision.current += 1; setBusy(false); }
  }

  const send = (event: FormEvent) => {
    event.preventDefault();
    if (!current || (!draft.trim() && images.current.length === 0)) return;
    if (request.current?.text !== draft) request.current = { text: draft, id: crypto.randomUUID() };
    const id = request.current.id;
    const attachments = images.current.slice();
    void run(async () => {
      adoptChat(await stageAction("managed", "send", { chat: selected, request: id, text: draft, attachments }));
      setDraft("");
      images.current = [];
      clearStashedImages(draftKey);
      request.current = null;
      atEnd.current = true;
    });
  };

  return <div className="wb-stage">
    <div className="wb-stage-bar">
      <select aria-label={t("workspace.managed")} value={selected} disabled={busy} onChange={event => { select(event.target.value); setError(""); request.current = null; }}>
        <option value="">{t("workspace.managed_select")}</option>
        {list.map(item => <option key={item.id} value={item.id}>{item.name} · {engineName(item.engine)}</option>)}
      </select>
      {([1, 2, 4] as const).map(count => <button type="button" key={count} aria-pressed={layout === count} onClick={() => setLayout(count)}>{t(count === 1 ? "workspace.split_one" : count === 2 ? "workspace.split_two" : "workspace.split_four")}</button>)}
      <button type="button" disabled={busy} onClick={() => setCreating(!creating)}><Plus size={15} />{t("workspace.managed_new")}</button>
      {current && <button type="button" disabled={busy} onClick={() => setHandoff(!handoff)}>{t("workspace.handoff")}</button>}
    </div>
    {creating && <ManagedCreateForm room={room} busy={busy} onClose={() => setCreating(false)} onCreated={result => void run(async () => {
      const created = await stageAction<Conversation>("managed", "snapshot", { chat: result.id });
      setList(previous => [created, ...previous]);
      adoptChat(created);
      select(created.id);
      setCreating(false);
    })} />}
    {handoff && current && <HandoffDialog room={room} chat={current.id} busy={busy} onDone={created => void run(async () => {
      setHandoff(false);
      if (!created) return;
      select(created);
      setList(await stageAction("managed", "list", { room }));
    })} />}
    {error && <div className="wb-error" role="alert">{error}</div>}
    {current ? <>
      <div className="wb-stage-bar wb-stage-details">
        <div><strong>{current.name} · {engineName(current.engine)}</strong><small title={current.cwd}>{current.cwd}</small></div>
        <span className="wb-status" data-status={current.status}>{t(`workspace.managed_${current.status}`)}</span>
        <small>{current.usage?.known && typeof current.usage.costUsd === "number" ? t("workspace.cost", { usd: current.usage.costUsd.toFixed(4) }) : t("workspace.cost_unknown")}</small>
      </div>
      {current.detail && <div className="wb-info" role="status">{current.detail}</div>}
      {layout === 1 && <div className="wb-feed" ref={feed} onScroll={event => { const el = event.currentTarget; atEnd.current = el.scrollHeight - el.clientHeight - el.scrollTop < 80; }}>
        {current.messages.map(message => <article className="wb-entry" key={message.key ?? message.id}>
          <div className="wb-entry-meta"><strong>{message.role === "user" ? t("workspace.you") : message.role === "assistant" ? engineName(current.engine) : t("workspace.managed_activity")}</strong></div>
          {message.role === "thinking" || message.kind === "thinking" ? <details className="wb-tool"><summary>{t("workspace.thinking")}</summary><MarkdownContent text={message.text} /></details>
            : message.role === "tool" || message.kind === "tool" ? <ToolCallCard text={message.text} /> : <MarkdownContent text={message.text} />}
        </article>)}
      </div>}
      {current.queued?.map(item => <div key={item.id} className="wb-info">{t("workspace.queue")}: {item.text}
        <button type="button" disabled={busy} onClick={() => void run(async () => adoptChat(await stageAction("managed", "cancel_queued", { chat: selected, id: item.id })))}>{t("workspace.cancel")}</button>
      </div>)}
      {layout > 1 && <ManagedGrid ids={[selected, ...list.map(item => item.id).filter(id => id !== selected)].slice(0, layout)} layout={layout} onFocus={select} />}
      {current.approval && <InteractionCard approval={current.approval} disabled={busy} risk={t("workspace.high_risk")} allow={t("workspace.managed_allow")} deny={t("workspace.managed_deny")} onSubmit={(kind, fields) => void run(async () => {
        adoptChat(await stageAction("managed", kind, { chat: selected, ...fields }));
      })} />}
      <form className="wb-composer" onSubmit={running ? event => event.preventDefault() : send}>
        <ComposerAssist room={room} value={draft} disabled={busy} label={t("workspace.message")} images={images} storageKey={draftKey} onChange={setDraft} onCommand={command => {
          if (command === "clear") { setDraft(""); images.current = []; }
          if (command === "handoff") setHandoff(true);
        }} />
        {running && <button type="button" disabled={busy} onClick={() => void run(async () => adoptChat(await stageAction("managed", "stop", { chat: selected })))}><Square size={14} />{t("workspace.managed_stop")}</button>}
        {running && <button type="button" disabled={busy || !draft.trim()} onClick={() => void run(async () => {
          adoptChat(await stageAction("managed", "steer", { chat: selected, request: crypto.randomUUID(), text: draft }));
          setDraft("");
        })}>{t("workspace.steer")}</button>}
        {running ? <button type="button" disabled={busy || !draft.trim()} onClick={() => void run(async () => {
          adoptChat(await stageAction("managed", "queue", { chat: selected, request: crypto.randomUUID(), text: draft }));
          setDraft("");
        })}>{t("workspace.queue")}</button> : <button className="wb-primary" disabled={busy || (!draft.trim() && images.current.length === 0)}><ArrowUp size={16} />{t("workspace.send")}</button>}
      </form>
    </> : <div className="wb-empty"><h2>{t("workspace.managed")}</h2><p>{t("workspace.managed_hint")}</p></div>}
  </div>;
}
