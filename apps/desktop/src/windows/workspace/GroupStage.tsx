import { useEffect, useRef, useState, type FormEvent } from "react";
import { ArrowUp, MessageSquare } from "lucide-react";
import { useI18n } from "../../i18n";
import { DistillTask } from "./views/DistillTask";
import { ComposerAssist } from "./chat/ComposerAssist";
import { MarkdownContent } from "./chat/MarkdownContent";
import { TaskRelations, type Child, type Policy } from "./Coordination";
import { clearStashedImages, draftStamp, touchDraft, useDraft, useDraftImages, workbenchAction } from "./workspaceApi";

interface Member { id: string; name: string }
export interface FeedEntry {
  id: string; kind: "message" | "task"; text: string; at: number; bot?: string; status?: string;
  result?: string; detail?: string; parent?: string; notice?: string; children?: Child[]; botId?: string;
  costUsd?: number | null; tokensIn?: number | null; tokensOut?: number | null;
}
interface Snapshot { room: string | null; members: Member[]; items: FeedEntry[]; policy?: Policy }

const closable = ["queued", "offline", "sent", "waiting", "uncertain", "needs_input"];
const settled = ["completed", "failed", "cancelled", "closed"];

function visibleStatus(entry: FeedEntry) {
  if (["sent", "waiting"].includes(entry.status ?? "") && entry.children?.some(child => !settled.includes(child.status))) return "waiting_children";
  return entry.status;
}

export function GroupStage<T extends Snapshot>({ data, busy, highlight, focusSeq = 0, run, setData, jump, openSession }: {
  data: T;
  busy: boolean;
  highlight: string | null;
  focusSeq?: number;
  run: (job: () => Promise<void>) => void;
  setData: (next: T) => void;
  jump: (task: string) => void;
  openSession: (room: string, bot: string) => void;
}) {
  const { t } = useI18n();
  const room = data.room ?? "";
  const draftKey = `agent-hud-workspace-draft:${room}`;
  const [draft, setDraft] = useDraft(draftKey);
  const [recipient, setRecipient] = useState("");
  const pane = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  const request = useRef<{ key: string; id: string; rev: number } | null>(null);
  const images = useDraftImages(draftKey);
  const policy = data.policy ?? { commander: null, paused: false, parallel: 2 };
  const located = useRef(0);
  useEffect(() => {
    if (!highlight) return;
    if (!focusSeq || located.current === focusSeq) return;
    atEnd.current = false;
    const node = document.getElementById(`workbench-${highlight}`);
    if (!node) return;
    node.scrollIntoView({ block: "center" });
    located.current = focusSeq;
  }, [highlight, data.items, focusSeq]);
  useEffect(() => { if (pane.current && atEnd.current) pane.current.scrollTop = pane.current.scrollHeight; }, [data.items]);
  const send = (event: FormEvent) => {
    event.preventDefault();
    if (!room || (!draft.trim() && images.length === 0)) return;
    const key = JSON.stringify([room, recipient, draft, images]);
    if (request.current?.key !== key) request.current = { key, id: crypto.randomUUID(), rev: draftStamp(draftKey) };
    const id = request.current.id;
    const rev = request.current.rev;
    const attachments = images.slice();
    void run(async () => {
      setData(await workbenchAction<T>({ kind: "post", room, text: draft, bot: recipient || null, request: id, attachments }));
      if (draftStamp(draftKey) !== rev) return;
      setDraft("");
      clearStashedImages(draftKey);
      localStorage.setItem(`agent-hud-workspace-draft:${room}`, "");
      atEnd.current = true;
      request.current = null;
    });
  };
  return <>
    <div className="wb-feed" ref={pane} onScroll={event => { const el = event.currentTarget; atEnd.current = el.scrollHeight - el.clientHeight - el.scrollTop < 80; }}>
      {data.items.length === 0 && <div className="wb-empty"><MessageSquare size={27} /><h2>{t("workspace.empty_room")}</h2><p>{t("workspace.empty_room_hint")}</p></div>}
      {data.items.map(item => <article className="wb-entry" data-kind={item.kind} data-highlight={item.id === highlight} id={`workbench-${item.id}`} key={item.id}>
        <div className="wb-entry-meta"><strong>{item.bot ? `@${item.bot}` : t("workspace.you")}</strong>
          <time dateTime={new Date(item.at).toISOString()}>{new Date(item.at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</time>
          {item.status && <span className="wb-status" data-status={visibleStatus(item)}>{t(`workspace.status_${visibleStatus(item)}`)}</span>}
          {item.kind === "task" && <small>{typeof item.costUsd === "number" ? t("workspace.cost", { usd: item.costUsd.toFixed(4) }) : t("workspace.cost_unknown")}</small>}
          {(typeof item.tokensIn === "number" || typeof item.tokensOut === "number") && <small>{t("workspace.tokens", { input: item.tokensIn ?? 0, output: item.tokensOut ?? 0 })}</small>}
        </div>
        <MarkdownContent text={item.text} />
        {item.detail && <small>{item.detail}</small>}
        {item.result && <div className="wb-result"><b>{t(item.status === "needs_input" ? "workspace.needs_you" : "workspace.result")}</b><MarkdownContent text={item.result} /></div>}
        <TaskRelations parent={item.parent} children={item.children} notice={item.notice} jump={jump} />
        {item.status === "offline" && <button type="button" className="wb-subtle" disabled={busy} onClick={() => void run(async () => setData(await workbenchAction<T>({ kind: "retry_offline", room, task: item.id })))}>{t("workspace.retry")}</button>}
        {item.status && closable.includes(item.status) && <button className="wb-subtle" disabled={busy} onClick={() => void run(async () => setData(await workbenchAction<T>({ kind: "close_task", room, task: item.id })))}>{t(item.status === "queued" || item.status === "offline" ? "workspace.cancel" : "workspace.close_task")}</button>}
        {item.status === "completed" && <DistillTask task={item.id} room={room} busy={busy} run={run} />}
        {item.botId && <button type="button" className="wb-subtle" disabled={busy} onClick={() => openSession(room, item.botId!)}>{t("workspace.open_original")}</button>}
      </article>)}
    </div>
    <form className="wb-composer" onSubmit={send}>
      <select aria-label={t("workspace.recipient")} value={recipient} disabled={busy} onChange={event => setRecipient(event.target.value)}>
        <option value="">{t("workspace.post_to_room")}</option>
        {data.members.map(member => <option key={member.id} value={member.id}>@{member.name}{member.id === policy.commander ? ` · ${t("workspace.commander")}` : ""}</option>)}
      </select>
      <ComposerAssist room={room} value={draft} disabled={busy} label={t("workspace.message")} images={images} storageKey={draftKey} onChange={next => { touchDraft(draftKey); setDraft(next); }} onCommand={command => { if (command === "clear") { touchDraft(draftKey); setDraft(""); clearStashedImages(draftKey); } }} />
      <button className="wb-primary" disabled={busy || (!draft.trim() && images.length === 0)}><ArrowUp size={16} />{t(recipient ? "workspace.assign" : "workspace.send")}</button>
    </form>
  </>;
}
