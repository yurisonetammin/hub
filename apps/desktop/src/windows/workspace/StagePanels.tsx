import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState, type FormEvent } from "react";
import { ChevronDown, Columns2, GitBranch, LayoutGrid, PanelsTopLeft, Plus, Square } from "lucide-react";
import { AgentIcon } from "../../components/AgentBadge";
import { useI18n } from "../../i18n";
import { ChatStream, type StreamMessage } from "./chat/ChatStream";
import { InteractionCard, type ApprovalCard } from "./chat/InteractionCard";
import { UnifiedComposer } from "./chat/UnifiedComposer";
import "./chat/chat.css";
import { HandoffDialog } from "./HandoffDialog";
import { toAgentKind } from "./layout/engineMeta";
import type { SidebarChild } from "./layout/SessionSidebar";
import { ManagedCreateForm } from "./ManagedCreateForm";
import { ManagedGrid } from "./views/ManagedGrid";
import { clearStashedImages, draftStamp, stageAction, useDraft, useDraftImages } from "./workspaceApi";
import { applyConversation, useEventCursor, type WorkspaceEvent } from "./workspaceEvents";

export { stageAction };

interface Chat { id: string; name: string; native?: string; cwd: string; status: string; engine: string }
interface Queued { id: string; text: string }
interface Usage { known?: boolean; costUsd?: number }
interface Conversation extends Chat {
  messages: StreamMessage[]; approval?: ApprovalCard; detail?: string; queued?: Queued[];
  eventSeq?: number; usage?: Usage; model?: string | null; reasoning?: string | null; sandbox?: string | null;
}
export const engineName = (engine?: string | null) => engine === "claude-code" ? "Claude Code" : !engine || engine === "codex" ? "Codex" : engine;

export function ManagedPanel({ room, selected, select, creating, onCreating, childrenList = [], onOpenChild }: {
  room: string;
  selected: string;
  select: (id: string) => void;
  creating?: boolean;
  onCreating?: (open: boolean) => void;
  childrenList?: SidebarChild[];
  onOpenChild?: (child: SidebarChild) => void;
}) {
  const { t } = useI18n();
  const [list, setList] = useState<Chat[]>([]);
  const [chat, setChat] = useState<Conversation>();
  const [localCreate, setLocalCreate] = useState(false);
  const [handoff, setHandoff] = useState(false);
  const [layout, setLayout] = useState<1 | 2 | 4>(1);
  const [options, setOptions] = useState(false);
  const [expandedChat, setExpandedChat] = useState("");
  const draftKey = `agent-hud-workspace-draft:chat:${selected || room}`;
  const [draft, setDraft] = useDraft(draftKey);
  const images = useDraftImages(draftKey);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const request = useRef<{ signature: string; chat: string; id: string; rev: number } | null>(null);
  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  const feed = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  const revision = useRef(0);
  const cursor = useEventCursor();
  const showCreate = creating ?? localCreate;
  const setShowCreate = onCreating ?? setLocalCreate;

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
      void stageAction<Chat[]>("managed", "list", { room }).then(result => {
        if (live && start === revision.current) {
          setList(result);
          if (!selected && result[0]) select(result[0].id);
        }
      }).catch(reason => { if (live && start === revision.current) setError(String(reason)); });
    };
    refresh();
    return () => { live = false; };
  }, [room]);

  const wave = useRef(0);
  useEffect(() => {
    if (!selected) return;
    let live = true;
    atEnd.current = true;
    const chatId = selected;
    const ticket = ++wave.current;
    const refresh = () => {
      void stageAction<Conversation>("managed", "snapshot", { chat: chatId }).then(result => {
        if (!live || wave.current !== ticket || selectedRef.current !== chatId || result.id !== chatId) return;
        cursor.noteSnapshot(result.eventSeq, () => setChat(result), applyLive);
      }).catch(reason => { if (live && wave.current === ticket) setError(String(reason)); });
    };
    refresh();
    const events = listen<WorkspaceEvent>("workspace://event", event => { if (live) cursor.deliver(event.payload, applyLive); });
    const timer = window.setInterval(() => { if (live && document.hasFocus()) refresh(); }, 30_000);
    return () => { live = false; window.clearInterval(timer); void events.then(off => off()).catch(() => {}); };
  }, [selected]);

  useEffect(() => {
    const el = feed.current;
    if (!el) return;
    const follow = () => { if (atEnd.current) el.scrollTop = el.scrollHeight; };
    const resize = new ResizeObserver(follow);
    resize.observe(el);
    follow();
    return () => resize.disconnect();
  }, [current?.id, layout]);
  useEffect(() => { if (feed.current && atEnd.current) feed.current.scrollTop = feed.current.scrollHeight; }, [current?.messages]);

  async function run(job: () => Promise<void>) {
    revision.current += 1;
    setBusy(true);
    setError("");
    try { await job(); } catch (reason) { setError(String(reason)); } finally { revision.current += 1; setBusy(false); }
  }

  const send = (event: FormEvent) => {
    event.preventDefault();
    if (!current || (!draft.trim() && images.length === 0)) return;
    const signature = JSON.stringify([room, selected, draft, images]);
    if (request.current?.signature !== signature) {
      request.current = { signature, chat: selected, id: crypto.randomUUID(), rev: draftStamp(draftKey) };
    }
    const id = request.current.id;
    const origin = selected;
    const originKey = draftKey;
    const rev = request.current.rev;
    const text = draft;
    const attachments = images.slice();
    void run(async () => {
      const result = await stageAction<Conversation>("managed", "send", { chat: origin, request: id, text, attachments });
      if (selectedRef.current !== origin || draftStamp(originKey) !== rev) return;
      adoptChat(result);
      setDraft("");
      clearStashedImages(originKey);
      request.current = null;
      atEnd.current = true;
    });
  };

  const hasChildren = !!current && childrenList.length > 0;
  const childrenOpen = hasChildren && expandedChat === selected;
  return <div className="wb-stage wb-managed">
    {selected && <div className="wb-session-toolbar">
      {hasChildren && <button type="button" className="wb-child-summary" aria-expanded={childrenOpen}
        onClick={() => setExpandedChat(childrenOpen ? "" : selected)}>
        <GitBranch size={14} />{t("workspace.subagents_count", { count: childrenList.length })}
        <span>{childrenList[0].name}</span><ChevronDown size={13} />
      </button>}
      {current && <small>{current.usage?.known && typeof current.usage.costUsd === "number"
        ? t("workspace.cost", { usd: current.usage.costUsd.toFixed(4) }) : t("workspace.cost_unknown")}</small>}
      <button type="button" className="wb-subtle" aria-expanded={options} onClick={() => setOptions(v => !v)}
        title={t("workspace.session_options")} aria-label={t("workspace.session_options")}>
        <PanelsTopLeft size={14} /><span>{t("workspace.session_options")}</span>
      </button>
    </div>}
    {childrenOpen && <div className="wb-substrip-list">
      {childrenList.map(child => <button key={child.id} type="button" className="wb-subtle" onClick={() => onOpenChild?.(child)}>
        {child.name} · {t(`workspace.status_${child.status}`)}
      </button>)}
    </div>}
    {(options || (!selected && list.length > 0)) && <div className="wb-stage-bar">
      {current && <AgentIcon agent={toAgentKind(current.engine)} size={15} />}
      <select aria-label={t("workspace.managed")} value={selected} disabled={busy} onChange={event => { select(event.target.value); setError(""); request.current = null; }}>
        <option value="">{t("workspace.managed_select")}</option>
        {list.map(item => <option key={item.id} value={item.id}>{item.name} · {engineName(item.engine)}</option>)}
      </select>
      <div className="wb-actions">
        {([1, 2, 4] as const).map(count => <button type="button" key={count} className="wb-icon-btn" title={t(count === 1 ? "workspace.split_one" : count === 2 ? "workspace.split_two" : "workspace.split_four")}
          aria-pressed={layout === count} onClick={() => setLayout(count)}>
          {count === 1 ? <Square size={13} /> : count === 2 ? <Columns2 size={13} /> : <LayoutGrid size={13} />}
        </button>)}
        <button type="button" className="wb-subtle" disabled={busy} onClick={() => setShowCreate(!showCreate)}><Plus size={14} />{t("workspace.managed_new")}</button>
        {current && <button type="button" className="wb-subtle" disabled={busy} onClick={() => setHandoff(!handoff)}>{t("workspace.handoff")}</button>}
      </div>
    </div>}

    {showCreate && <ManagedCreateForm room={room} busy={busy} onClose={() => setShowCreate(false)} onCreated={result => void run(async () => {
      const created = await stageAction<Conversation>("managed", "snapshot", { chat: result.id });
      setList(previous => [created, ...previous]);
      adoptChat(created);
      select(created.id);
      setShowCreate(false);
    })} />}
    {handoff && current && <HandoffDialog room={room} chat={current.id} busy={busy} onDone={created => void run(async () => {
      setHandoff(false);
      if (!created) return;
      select(created);
      setList(await stageAction("managed", "list", { room }));
    })} />}
    {error && <div className="wb-error" role="alert">{error}</div>}

    {current ? <>
      {current.detail && <div className="wb-info" role="status">{current.detail}</div>}
      {layout === 1 && <div className="wb-feed" ref={feed} onScroll={event => { const el = event.currentTarget; atEnd.current = el.scrollHeight - el.clientHeight - el.scrollTop < 80; }}>
        <ChatStream engine={current.engine} label={engineName(current.engine)} messages={current.messages} />
      </div>}
      {layout > 1 && <ManagedGrid ids={[selected, ...list.map(item => item.id).filter(id => id !== selected)].slice(0, layout)} layout={layout} onFocus={select} />}
      {current.queued?.map(item => <div key={item.id} className="wb-info">{t("workspace.queue")}: {item.text}
        <button type="button" className="wb-subtle" disabled={busy} onClick={() => void run(async () => adoptChat(await stageAction("managed", "cancel_queued", { chat: selected, id: item.id })))}>{t("workspace.cancel")}</button>
      </div>)}
      {current.approval && <InteractionCard key={current.approval.token} approval={current.approval} disabled={busy} risk={t("workspace.high_risk")} allow={t("workspace.managed_allow")} deny={t("workspace.managed_deny")} onSubmit={(kind, fields) => void run(async () => {
        adoptChat(await stageAction("managed", kind, { chat: selected, ...fields }));
      })} />}
      {layout === 1 && <div className="wb-artwork" aria-hidden="true" />}
      <UnifiedComposer room={room} engine={current.engine} engineLabel={engineName(current.engine)} model={current.model}
        reasoning={current.reasoning} sandbox={current.sandbox} running={running} busy={busy} value={draft} images={images} storageKey={draftKey}
        onChange={setDraft} onPrefs={next => void run(async () => adoptChat(await stageAction("managed", "update_prefs", { chat: selected, ...next })))}
        onCommand={command => { if (command === "handoff") setHandoff(true); }}
        onSend={send}
        onStop={() => void run(async () => adoptChat(await stageAction("managed", "stop", { chat: selected })))}
        onSteer={() => void run(async () => { adoptChat(await stageAction("managed", "steer", { chat: selected, request: crypto.randomUUID(), text: draft })); setDraft(""); })}
        onQueue={() => void run(async () => { adoptChat(await stageAction("managed", "queue", { chat: selected, request: crypto.randomUUID(), text: draft })); setDraft(""); })} />
    </> : !selected && !showCreate && <div className="wb-empty wb-welcome">
      <h2>{t("workspace.managed")}</h2><p>{t("workspace.managed_hint")}</p>
      <button type="button" className="wb-primary" disabled={busy} onClick={() => setShowCreate(true)}>
        <Plus size={15} />{t("workspace.managed_new")}
      </button>
    </div>}
  </div>;
}
