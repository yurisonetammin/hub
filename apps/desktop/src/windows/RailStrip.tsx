import {
  ArrowLeftRight,
  BellOff,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  GripHorizontal,
  GripVertical,
} from "lucide-react";
import { api } from "../api";
import { ClipboardOffer } from "../components/ClipboardOffer";
import { useI18n } from "../i18n";
import type { AgentKind, HudSnapshot } from "../types";
import type { ScreenHudView } from "../screenTypes";
import { AgentIcon, STATUS_META, getAgentMeta } from "../components/AgentBadge";
import { nextDockSide } from "../screenLayout";

interface Props {
  snapshot: HudSnapshot;
  screen: ScreenHudView | undefined;
  glowColor: string;
  pulseCls: string;
  quotaColor: string;
  quotaPct: number;
  quotaTitle: string;
  surfaceBg: string;
  borderColor: string;
}

/**
 * The rail strip itself, on a vertical edge as a capsule column or on a
 * horizontal edge as a row. Both orientations share the same controls: drag
 * grip (native drag — the window follows the held button), expand, capsules,
 * quota meter, and the dock-side cycle.
 */
export function RailStrip({
  snapshot,
  screen,
  glowColor,
  pulseCls,
  quotaColor,
  quotaPct,
  quotaTitle,
  surfaceBg,
  borderColor,
}: Props) {
  const { t } = useI18n();
  const side = screen?.dock_side ?? snapshot.config.dock_side;
  const horizontal = side === "top" || side === "bottom";

  const agentFilter = screen?.agent_filter ?? [];
  const eligible = (kind: AgentKind) =>
    agentFilter.length === 0 || agentFilter.includes(kind);
  const activeItems = snapshot.sessions
    .filter((s) => eligible(s.agent))
    .slice(0, 4);
  const standbyAgents: AgentKind[] = ["codex", "antigravity", "workbuddy"].filter(
    (agent) => eligible(agent as AgentKind)
  ) as AgentKind[];

  const edgeRoundClass = horizontal
    ? side === "top"
      ? "rounded-b-2xl rounded-t-none border-t-0"
      : "rounded-t-2xl rounded-b-none border-b-0"
    : side === "right"
      ? "rounded-l-2xl rounded-r-none border-r-0"
      : "rounded-r-2xl rounded-l-none border-l-0";

  const handleDragStart = (e: React.PointerEvent) => {
    // The native poller carries the drag from here and commits on release.
    e.preventDefault();
    void api.dragRailStart().catch(() => {});
  };

  const orientationCls = horizontal ? "flex-row" : "flex-col";
  const gripIcon = horizontal ? (
    <GripHorizontal className="h-3.5 w-3.5" />
  ) : (
    <GripVertical className="h-3.5 w-3.5 rotate-90" />
  );
  const gripCls = horizontal ? "h-8 w-5 cursor-ew-resize" : "h-5 w-8 cursor-ns-resize";
  const ExpandIcon = horizontal
    ? side === "top"
      ? ChevronDown
      : ChevronUp
    : side === "right"
      ? ChevronLeft
      : ChevronRight;

  return (
    <div
      data-hud-region
      className={`relative flex ${orientationCls} items-center justify-between border py-2.5 px-2.5 shadow-2xl backdrop-blur-xl transition-all duration-200 ${edgeRoundClass}`}
      style={{
        backgroundColor: surfaceBg,
        borderColor,
      }}
    >
      {/* Status / quota glow edge strip */}
      <div
        className={`absolute rounded-full transition-colors duration-300 ${pulseCls} ${
          horizontal
            ? side === "top"
              ? "top-0 left-3 right-3 h-[3px]"
              : "bottom-0 left-3 right-3 h-[3px]"
            : side === "right"
              ? "right-0 top-3 bottom-3 w-[3px]"
              : "left-0 top-3 bottom-3 w-[3px]"
        }`}
        style={{
          backgroundColor: glowColor,
          boxShadow: `0 0 12px ${glowColor}`,
        }}
      />

      {/* Drag handle + Expand trigger */}
      <div className="flex flex-col items-center gap-1">
        <button
          type="button"
          onPointerDown={handleDragStart}
          className={`flex items-center justify-center rounded-md text-slate-500 hover:bg-slate-800/80 hover:text-slate-300 ${gripCls}`}
          title={t("rail.drag_hint")}
        >
          {gripIcon}
        </button>

        <button
          type="button"
          onClick={() => void api.setDrawerVisible(true)}
          className="flex h-7 w-8 items-center justify-center rounded-lg bg-slate-900/90 border border-slate-700/70 text-slate-200 hover:bg-slate-800 transition cursor-pointer"
          title={`${t("rail.expand")} (${snapshot.config.hotkey_toggle_drawer})`}
        >
          <ExpandIcon data-hud-accent className="h-4 w-4" />
        </button>
      </div>

      {/* Agent Capsules */}
      <div className={`flex items-center gap-2 my-1 ${horizontal ? "flex-row" : "flex-col"}`}>
        {activeItems.length > 0
          ? activeItems.map((sess) => {
              const aMeta = getAgentMeta(sess.agent);
              const sMeta = STATUS_META[sess.status];
              const sessHighRisk = snapshot.approvals.some(
                (a) => a.session_id === sess.id && a.risk_level === "high"
              );
              const detailParts = [
                aMeta.label,
                sess.client_surface,
                sess.model,
                `${sess.title} (${t(`status.${sess.status}`)})`,
              ].filter(Boolean);
              return (
                <button
                  key={sess.id}
                  data-hud-session={sess.id}
                  type="button"
                  onClick={() => void api.setDrawerVisible(true)}
                  className={`relative flex h-9 w-9 items-center justify-center rounded-xl ring-1 transition hover:scale-105 cursor-pointer ${aMeta.badgeBg} ${aMeta.badgeText} ${aMeta.ring}`}
                  title={detailParts.join(" · ")}
                >
                  <AgentIcon agent={sess.agent} size={17} />
                  <span
                    className={`absolute -top-0.5 -right-0.5 h-2.5 w-2.5 rounded-full ring-2 ring-slate-950 ${
                      sessHighRisk || sess.rate_limited
                        ? "bg-rose-500 hud-glow-pulse"
                        : sMeta.dotClass
                    }`}
                  />
                  {sess.pending_approval_count > 0 && (
                    <span
                      className={`absolute -bottom-1 -right-1 flex h-4 min-w-4 items-center justify-center rounded-full px-1 text-[9.5px] font-bold ${
                        sessHighRisk
                          ? "bg-rose-500 text-white"
                          : "bg-amber-400 text-slate-950"
                      }`}
                    >
                      {sess.pending_approval_count}
                    </span>
                  )}
                </button>
              );
            })
          : standbyAgents.map((agent) => {
              const aMeta = getAgentMeta(agent);
              return (
                <button
                  key={agent}
                  type="button"
                  onClick={() => void api.setDrawerVisible(true)}
                  className="flex h-9 w-9 items-center justify-center rounded-xl border border-slate-800 bg-slate-900/70 text-slate-400 hover:border-slate-700 hover:text-slate-200 transition cursor-pointer"
                  title={`${aMeta.label} · ${t("rail.idle_label")}`}
                >
                  <AgentIcon agent={agent} size={16} />
                </button>
              );
            })}
      </div>

      {/* Quick actions + Quota Glow Bar */}
      <div className="flex flex-col items-center gap-1.5">
        {snapshot.config.clipboard_watch && <ClipboardOffer />}
        {snapshot.config.dnd && (
          <span
            className="flex h-6 w-6 items-center justify-center rounded-md bg-amber-500/15 text-amber-300"
            title={t("rail.dnd_label")}
          >
            <BellOff className="h-3.5 w-3.5" />
          </span>
        )}
        <div
          data-hud-widget="quota"
          className={`${horizontal ? "w-1.5 h-8" : "w-8 h-1.5"} rounded-full bg-slate-800 overflow-hidden`}
          title={quotaTitle}
        >
          <div
            className={`${horizontal ? "w-full" : "h-full"} rounded-full transition-all duration-300`}
            style={{
              height: horizontal ? `${quotaPct}%` : undefined,
              width: horizontal ? undefined : `${quotaPct}%`,
              backgroundColor: quotaColor,
            }}
          />
        </div>
        <button
          type="button"
          onClick={() => void api.setDockSide(nextDockSide(side))}
          className="flex h-7 w-8 items-center justify-center rounded-lg border border-slate-800 bg-slate-900/80 text-slate-400 hover:border-slate-700 hover:text-slate-200 transition cursor-pointer"
          title={t("rail.switch_dock")}
        >
          <ArrowLeftRight className="h-3.5 w-3.5" />
        </button>
      </div>
    </div>
  );
}
