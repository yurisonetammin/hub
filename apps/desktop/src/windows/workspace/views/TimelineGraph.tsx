import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { AgentIcon } from "../../../components/AgentBadge";
import { useI18n } from "../../../i18n";
import { engineColor, toAgentKind } from "../layout/engineMeta";
import { workbenchAction } from "../workspaceApi";

interface Lane { id: string; label: string; engine?: string | null }
interface TimelineEvent {
  id: string; at: number; kind: string; fromLane: string; toLane: string; actor: string; fromActor?: string;
  engine?: string | null; summary: string; status: string; durationMs?: number | null; taskId?: string | null;
  chatId?: string | null; room?: string | null; isRelay?: boolean; isError?: boolean;
}
interface TimelineData { lanes: Lane[]; events: TimelineEvent[]; counts: { all: number; relay: number; error: number } }

const empty: TimelineData = { lanes: [], events: [], counts: { all: 0, relay: 0, error: 0 } };
const visibleLimit = 9;

function formatTime(at: number) {
  if (!at || at < 1_000_000) return "";
  return new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

function formatDuration(ms?: number | null) {
  if (ms == null || ms < 1000) return "";
  const secs = Math.round(ms / 1000);
  if (secs < 60) return `${secs}s`;
  return `${Math.max(1, Math.round(secs / 60))}m`;
}

export function TimelineGraph({ room, chat, onJumpTask, onJumpChat }: {
  room: string;
  chat?: string;
  onJumpTask: (task: string) => void;
  onJumpChat: (room: string, chat: string) => void;
}) {
  const { t } = useI18n();
  const [data, setData] = useState<TimelineData>(empty);
  const [filter, setFilter] = useState<"all" | "relay" | "error">("all");
  const [older, setOlder] = useState(false);
  const list = useRef<HTMLDivElement>(null);
  const follow = useRef(true);

  useEffect(() => {
    let active = true;
    setData(empty);
    setOlder(false);
    const load = () => void workbenchAction<TimelineData>({ kind: "timeline", room: room || null, chat: chat || null })
      .then(next => { if (active) setData(next); })
      .catch(() => { if (active) setData(empty); });
    load();
    const timer = window.setInterval(load, 4000);
    return () => { active = false; window.clearInterval(timer); };
  }, [room, chat]);

  const filtered = data.events.filter(ev => filter === "all" ? true : filter === "relay" ? ev.isRelay : ev.isError);
  const rows = older ? filtered : filtered.slice(-visibleLimit);
  const latest = rows.at(-1)?.id;
  useLayoutEffect(() => {
    follow.current = !older;
    if (list.current) list.current.scrollTop = older ? 0 : list.current.scrollHeight;
  }, [older, filter, chat, room]);
  useLayoutEffect(() => {
    if (follow.current && list.current) list.current.scrollTop = list.current.scrollHeight;
  }, [latest]);
  const activeLanes = new Set(rows.flatMap(row => [row.fromLane, row.toLane]));
  const lanes = data.lanes.filter(lane => activeLanes.has(lane.id));
  const laneIndex = new Map(lanes.map((lane, index) => [lane.id, index]));
  // The SVG paths and HTML icons share a 0–100 horizontal coordinate system.
  const laneX = (id: string) => 18 + Math.min(4, laneIndex.get(id) ?? 0) * 64 / Math.max(1, Math.min(4, lanes.length - 1));

  return <>
    <div className="wb-tl-filters" role="group" aria-label={t("workspace.inspector_timeline")}>
      <button type="button" aria-pressed={filter === "all"} onClick={() => setFilter("all")}>
        {t("workspace.tl_all", { count: data.counts.all })}
      </button>
      <button type="button" aria-pressed={filter === "relay"} onClick={() => setFilter("relay")}>
        {t("workspace.tl_relay", { count: data.counts.relay })}
      </button>
      <button type="button" aria-pressed={filter === "error"} onClick={() => setFilter("error")}>
        {t("workspace.tl_error", { count: data.counts.error })}
      </button>
    </div>

    {filtered.length > visibleLimit && <button type="button" className="wb-subtle wb-tl-more" aria-expanded={older}
      onClick={() => setOlder(!older)}>{older ? t("workspace.tl_recent") : t("workspace.tl_older", { count: filtered.length - visibleLimit })}</button>}
    {rows.length === 0 ? <div className="wb-empty"><p>{t("workspace.tl_empty")}</p></div>
      : <div className="wb-tl-list" ref={list} onScroll={event => {
        const el = event.currentTarget;
        follow.current = !older && el.scrollHeight - el.clientHeight - el.scrollTop < 48;
      }}>
        {rows.map((ev, idx) => {
          const xFrom = laneX(ev.fromLane);
          const xTo = laneX(ev.toLane);
          const isUser = ev.kind === "message" && ev.fromLane === "user";
          const actorX = ev.kind === "reply" || ev.kind === "error" || isUser ? xFrom : xTo;
          const dur = formatDuration(ev.durationMs);
          const tone = ev.isError ? "error" : ev.status === "completed" ? "done" : "wait";
          const actor = isUser ? t("workspace.you") : ev.kind === "subagent" && ev.fromActor ? `${ev.fromActor} → ${ev.actor}` : ev.actor;
          const statusLabel = ev.kind === "approval" ? t("workspace.managed_approval")
            : ev.status === "completed" && dur ? t("workspace.tl_replied_in", { dur })
            : t(`workspace.status_${ev.status}`);

          return <div className="wb-tl-row" key={ev.id}>
            <div className="wb-tl-rail" aria-hidden="true">
              <svg viewBox="0 0 100 100" preserveAspectRatio="none">
                {lanes.slice(0, 5).map((lane, index) => {
                  const x = laneX(lane.id);
                  return <line key={lane.id} x1={x} x2={x} y1={0} y2={100} stroke={engineColor(lane.engine)}
                    strokeOpacity={index ? .55 : .88} strokeDasharray={index ? "3 4" : undefined} />;
                })}
                {xFrom !== xTo && <path d={`M ${xFrom} 4 C ${xFrom} 22 ${xTo} 22 ${xTo} 42`}
                  fill="none" stroke="var(--wb-jade)" strokeWidth={1.45} />}
              </svg>
              <span className="wb-tl-node" data-latest={idx === rows.length - 1} style={{left: actorX + "%", top: actorX === xFrom && xFrom !== xTo ? "10%" : "38%"}}>
                {!isUser && ev.engine ? <AgentIcon agent={toAgentKind(ev.engine)} size={15} /> : <i />}
              </span>
              {dur && <span className="wb-tl-duration" style={{left: Math.max(27, Math.min(73, actorX)) + "%"}}>{dur}</span>}
            </div>
            <div className="wb-tl-card">
              <div className="wb-tl-head">
                <strong title={actor}>{actor}</strong>
                <time>{formatTime(ev.at)}</time>
              </div>
              <div className="wb-tl-summary">{ev.summary}</div>
              {ev.taskId && <button type="button" className="wb-tl-jump" onClick={() => onJumpTask(ev.taskId!)}>↳ {t("workspace.tl_jump")}</button>}
              {!ev.taskId && ev.chatId && ev.room && <button type="button" className="wb-tl-jump" onClick={() => onJumpChat(ev.room!, ev.chatId!)}>↳ {t("workspace.tl_jump")}</button>}
              <div className="wb-tl-state" data-tone={tone}>{statusLabel}</div>
            </div>
          </div>;
        })}
      </div>}
  </>;
}
