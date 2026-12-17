import { useRef, useState } from "react";
import {
  ArrowUpRight, Check, CheckCheck, CircleCheck, CircleHelp, CircleStop, CircleX,
  Clock3, Folder, LoaderCircle, Play, ShieldAlert, SquareTerminal, X,
} from "lucide-react";
import { api } from "../api";
import { useI18n } from "../i18n";
import type { AgentKind } from "../types";
import { AgentIcon, getAgentMeta } from "./AgentBadge";
import { isPending, refreshAttention, useAttentionItems, type AttentionItem } from "./attentionFeed";
import "./attention.css";

const states = {
  open: ["waiting", Clock3, "amber"],
  external: ["external", ArrowUpRight, "amber"],
  sending: ["sending", LoaderCircle, "blue"],
  sent: ["sent", CheckCheck, "blue"],
  resumed: ["resumed", Play, "blue"],
  unknown: ["unknown", CircleHelp, "amber"],
  denied: ["failed_write", CircleX, "red"],
  completed: ["finished", CircleCheck, "green"],
  error: ["failed", CircleX, "red"],
  stopped: ["stopped", CircleStop, "gray"],
} as const;

function AttentionCard({ item, light }: { item: AttentionItem; light: boolean }) {
  const { t } = useI18n();
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [receipt, setReceipt] = useState("");
  const lock = useRef(false);
  const done = item.source === "task";
  const phase = done ? item.kind : item.phase === "open" && receipt ? receipt : item.phase;
  const [label, Status, tone] = states[phase as keyof typeof states] ?? states.unknown;
  const high = item.risk === "high";
  const pending = phase === "open";
  const cwd = item.target?.cwd;
  const command = item.summary.replace(/^(command|file_change)\r?\n/, "");
  const date = item.created_at ? new Date(item.created_at) : null;

  async function perform(action: "allow_once" | "deny" | "open" | "read") {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setNotice("");
    try {
      if (action === "open") await api.attentionOpen(item.id);
      else if (action === "read") await api.attentionSeen(item.id);
      else {
        const reply = await api.attentionDecide(item.id, item.rev, item.id + ":" + action, action);
        setReceipt(reply.phase === "rejected" ? "denied" : reply.phase);
      }
    } catch {
      if (action === "open" || action === "read") setNotice(t("attention." + action + "_failed"));
      else setReceipt("unknown");
    } finally {
      await refreshAttention();
      lock.current = false;
      setBusy(false);
    }
  }

  return (
    <article className="prism-card" data-tone={pending && high ? "red" : tone} data-state={phase} aria-busy={busy}>
      <header className="prism-meta">
        {item.agent && <AgentIcon agent={item.agent as AgentKind} size={17} light={light} />}
        <strong>{item.agent ? getAgentMeta(item.agent).label : t("attention.agent")}</strong>
        {item.target?.project && <span className="prism-project" title={cwd}><Folder size={12} />{item.target.project}</span>}
        <span className="prism-state" role="status"><Status size={13} />{t("attention." + label)}</span>
      </header>
      {item.title && <h3>{item.title}</h3>}
      {done ? <p className="prism-summary">{item.summary || t("attention.empty")}</p> : <>
        {pending && high && <p className="prism-warning"><ShieldAlert size={15}/>{t("attention.risk")}</p>}
        {command && <div className="prism-code hud-scroll"><SquareTerminal size={15}/><code>{command}</code></div>}
        {cwd && (pending || phase === "external") && <p className="prism-cwd" title={cwd}>{cwd}</p>}
        {phase === "unknown" && <p role="alert" className="prism-warning">{t("attention.uncertain")}</p>}
        {phase === "denied" && <p role="alert" className="prism-warning">{t("interaction.receipt_failed")}</p>}
      </>}
      {notice && <p role="alert" className="prism-warning">{notice}</p>}
      <footer className="prism-actions">
        {date && <time title={date.toLocaleString()} dateTime={date.toISOString()}>
          {date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })}
        </time>}
        {pending ? <>
          {item.actions.includes("deny") && <button type="button" disabled={busy} onClick={() => void perform("deny")}>
            <X size={14}/>{t("approval.deny")}</button>}
          {item.actions.includes("allow_once") && <button type="button" className="prism-primary" disabled={busy}
            onClick={() => void perform("allow_once")}><Check size={15}/>{t("approval.allow_once")}</button>}
        </> : <>
          {done && !item.seen && <button type="button" disabled={busy} onClick={() => void perform("read")}>
            <CheckCheck size={14}/>{t("attention.mark_read")}</button>}
          {item.target?.chat && <button type="button" className="prism-link" disabled={busy} onClick={() => void perform("open")}>
            {t("attention.open")}<ArrowUpRight size={14}/></button>}
        </>}
      </footer>
    </article>
  );
}

interface Props { light: boolean; showRequests: boolean; showMessages: boolean }

export function AttentionInbox({ light, showRequests, showMessages }: Props) {
  const { t } = useI18n();
  const items = useAttentionItems();
  const [limit, setLimit] = useState(3);
  const managed = items.filter(i => i.source === "managed" && i.phase !== "finished");
  const other = managed.filter(i => !isPending(i));
  const results = items.filter(i => i.source === "task" && i.phase === "finished").reverse()
    .sort((a, b) => Number(a.seen) - Number(b.seen));
  const visible = [
    ...(showRequests ? [...managed.filter(isPending), ...other] : []),
    ...(showMessages ? results.slice(0, limit) : []),
  ];
  if (!visible.length) return null;
  return <section className="prism-inbox" data-light={light} aria-label={t("interaction.requests")}>
    {visible.map(item => <AttentionCard key={item.id} item={item} light={light} />)}
    {showMessages && results.length > limit && <button className="prism-older" type="button" onClick={() => setLimit(n => n + 5)}>
      {t("attention.older")} · {results.length - limit}
    </button>}
  </section>;
}