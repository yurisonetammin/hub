import { useEffect, useState } from "react";
import { useI18n } from "../../../i18n";
import { engineColor } from "../layout/engineMeta";
import { workbenchAction } from "../workspaceApi";

interface Lane { id: string; label: string; engine?: string | null }
interface TimelineEvent {
  id: string; at: number; kind: string; fromLane: string; toLane: string; actor: string; fromActor?: string;
  engine?: string | null; summary: string; status: string; durationMs?: number | null; taskId?: string | null;
  chatId?: string | null; room?: string | null; isRelay?: boolean; isError?: boolean;
}
interface TimelineData { lanes: Lane[]; events: TimelineEvent[]; counts: { all: number; relay: number; error: number } }

const empty: TimelineData = { lanes: [], events: [], counts: { all: 0, relay: 0, error: 0 } };
const COL_STEP = 16;
const COL_PAD = 12;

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

  useEffect(() => {
    let active = true;
    const load = () => void workbenchAction<TimelineData>({ kind: "timeline", room: room || null, chat: chat || null })
      .then(next => { if (active) setData(next); })
      .catch(() => { if (active) setData(empty); });
    load();
    const timer = window.setInterval(load, 4000);
    return () => { active = false; window.clearInterval(timer); };
  }, [room, chat]);

  const rows = data.events.filter(ev => filter === "all" ? true : filter === "relay" ? ev.isRelay : ev.isError);
  const laneIndex = new Map(data.lanes.map((lane, index) => [lane.id, index]));
  const laneX = (id: string) => COL_PAD + Math.min(4, laneIndex.get(id) ?? 0) * COL_STEP;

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

    {rows.length === 0 ? <div className="wb-empty"><p>{t("workspace.tl_empty")}</p></div>
      : <div className="wb-tl-list">
        {rows.map((ev, idx) => {
          const xFrom = laneX(ev.fromLane);
          const xTo = laneX(ev.toLane);
          const color = engineColor(ev.engine);
          const dur = formatDuration(ev.durationMs);
          const tone = ev.isError ? "error" : ["completed"].includes(ev.status) ? "done" : "wait";
          const statusLabel = ev.kind === "approval" ? t("workspace.status_waiting")
            : ev.status === "completed" && dur ? t("workspace.tl_replied_in", { dur })
            : t(`workspace.status_${ev.status}`);

          return <div className="wb-tl-row" key={ev.id}>
            <svg className="wb-tl-rail" viewBox="0 0 86 64" preserveAspectRatio="none" aria-hidden="true">
              {data.lanes.slice(0, 5).map(lane => {
                const lx = laneX(lane.id);
                const dashed = ev.kind === "subagent" && lane.id === ev.toLane;
                return <line key={lane.id} x1={lx} y1={0} x2={lx} y2={64} stroke={engineColor(lane.engine)}
                  strokeOpacity={0.35} strokeWidth={1.6} strokeDasharray={dashed ? "3 3" : undefined} />;
              })}
              {xFrom !== xTo && <path d={`M ${xFrom} 12 C ${(xFrom + xTo) / 2} 12 ${(xFrom + xTo) / 2} 28 ${xTo} 28`}
                fill="none" stroke={color} strokeWidth={1.8} strokeOpacity={0.85} />}
              <circle cx={xTo} cy={22} r={idx === rows.length - 1 ? 5.5 : 4} fill={color} stroke="#141518" strokeWidth={1.6} />
              {dur && <g transform={`translate(${Math.max(4, Math.min(46, (xFrom + xTo) / 2 - 14))}, 2)`}>
                <rect width="34" height="14" rx="7" fill="#22252b" stroke={color} strokeWidth="0.9" />
                <text x="17" y="10" textAnchor="middle" fill="#dce2ec" fontSize="8.5">{dur}</text>
              </g>}
            </svg>
            <div className="wb-tl-card">
              <div className="wb-tl-head">
                <strong>{ev.kind === "subagent" && ev.fromActor ? `${ev.fromActor} → ${ev.actor}` : ev.actor}</strong>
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
