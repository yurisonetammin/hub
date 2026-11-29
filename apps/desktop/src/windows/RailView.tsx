import { useRef } from "react";
import {
  ArrowLeftRight,
  BellOff,
  ChevronLeft,
  ChevronRight,
  GripHorizontal,
} from "lucide-react";
import { api } from "../api";
import { ClipboardOffer } from "../components/ClipboardOffer";
import { useI18n } from "../i18n";
import type { AgentKind } from "../types";
import type { HudSnapshotEx } from "../screenTypes";
import { quotaGlowMetric } from "../quota";
import { AgentIcon, STATUS_META, getAgentMeta } from "../components/AgentBadge";
import {
  motionPulseClass,
  resolveGlowColor,
  resolveQuotaColor,
  surfaceRgba,
  THEME_PRESETS,
} from "../theme";
import { useHudPointer, useHudRegions } from "./useHudRegions";

interface Props {
  snapshot: HudSnapshotEx;
  screenId: string | null;
}

/**
 * One display's rail, on a fixed canvas: the window never moves between
 * collapse states, so expanding is a page repaint instead of a window move
 * WebView2 would chase with a stale frame. Collapsed, only the edge peek
 * strip is interactive (and the only accepted-input region).
 */
export function RailView({ snapshot, screenId }: Props) {
  const { t } = useI18n();
  const dragStartY = useRef<number | null>(null);

  const screen =
    snapshot.screens.find((s) => s.screen_id === screenId) ??
    snapshot.screens.find((s) => s.is_target);
  const isRight = (screen?.dock_side ?? snapshot.config.dock_side) === "right";
  const collapsed = screen
    ? screen.rail_collapsed
    : snapshot.rail_collapsed;

  const quota = quotaGlowMetric(snapshot);
  const { color: glowColor, shouldPulse } = resolveGlowColor(snapshot, quota.ratio);
  const pulseCls = shouldPulse
    ? motionPulseClass(snapshot.config.motion_level)
    : "";

  const quotaPct = Math.min(100, Math.max(0, quota.ratio * 100));
  const quotaColor = resolveQuotaColor(
    quota.ratio,
    snapshot.config.glow_warn_pct,
    snapshot.config.glow_danger_pct
  );

  const themeTokens =
    THEME_PRESETS[snapshot.config.theme] ?? THEME_PRESETS.obsidian;
  const surfaceBg = surfaceRgba(
    snapshot.config.theme,
    snapshot.config.surface_opacity
  );
  const motionRootCls =
    snapshot.config.motion_level === "reduced" ? "hud-reduced-motion" : "";

  const thisScreenId = screen?.screen_id ?? screenId;

  useHudRegions(thisScreenId, true);
  useHudPointer((pointer) => {
    void api.setHoverState("rail", pointer.inside);
  });

  const handleMouseEnter = () => {
    void api.setHoverState("rail", true);
  };

  const handleMouseLeave = () => {
    void api.setHoverState("rail", false);
  };

  const handleDragStart = (e: React.PointerEvent<HTMLButtonElement>) => {
    dragStartY.current = e.screenY;
    e.currentTarget.setPointerCapture(e.pointerId);
  };

  const handleDragEnd = (e: React.PointerEvent<HTMLButtonElement>) => {
    if (dragStartY.current === null) return;
    const delta = Math.round(e.screenY - dragStartY.current);
    dragStartY.current = null;
    if (Math.abs(delta) >= 6) {
      void api.nudgeRailY(delta);
    }
  };

  if (collapsed) {
    return (
      <div className={`relative h-full w-full ${motionRootCls}`}>
        {/* Edge peek strip: the only accepted-input region while collapsed. */}
        <div
          data-hud-region
          onMouseEnter={handleMouseEnter}
          onMouseLeave={handleMouseLeave}
          className={`absolute top-1/2 -translate-y-1/2 flex h-28 w-3 items-center justify-center ${
            isRight ? "right-0" : "left-0"
          }`}
        >
          <div
            className={`h-16 w-[6px] rounded-full transition-opacity duration-200 ${pulseCls}`}
            style={{
              backgroundColor: glowColor,
              boxShadow: `0 0 14px ${glowColor}`,
            }}
          />
        </div>
      </div>
    );
  }

  const activeItems = snapshot.sessions.slice(0, 4);
  const standbyAgents: AgentKind[] = ["codex", "antigravity", "workbuddy"];

  const edgeRoundClass = isRight
    ? "rounded-l-2xl rounded-r-none border-r-0"
    : "rounded-r-2xl rounded-l-none border-l-0";

  return (
    <div
      onMouseEnter={handleMouseEnter}
      onMouseLeave={handleMouseLeave}
      className={`h-full w-full flex items-center justify-center p-0.5 ${motionRootCls}`}
    >
      <div
        data-hud-region
        className={`relative flex h-full w-full flex-col items-center justify-between border py-2.5 shadow-2xl backdrop-blur-xl transition-all duration-200 ${edgeRoundClass}`}
        style={{
          backgroundColor: surfaceBg,
          borderColor: themeTokens.border,
        }}
      >
        {/* Vertical Status / Quota Glow Edge Strip */}
        <div
          className={`absolute top-3 bottom-3 w-[3px] rounded-full transition-colors duration-300 ${
            isRight ? "right-0" : "left-0"
          } ${pulseCls}`}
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
            onPointerUp={handleDragEnd}
            className="flex h-5 w-8 items-center justify-center rounded-md text-slate-500 hover:bg-slate-800/80 hover:text-slate-300 cursor-ns-resize"
            title={t("rail.drag_hint")}
          >
            <GripHorizontal className="h-3.5 w-3.5" />
          </button>

          <button
            type="button"
            onClick={() => void api.setDrawerVisible(true)}
            className="flex h-7 w-8 items-center justify-center rounded-lg bg-slate-900/90 border border-slate-700/70 text-slate-200 hover:bg-slate-800 transition cursor-pointer"
            title={`${t("rail.expand")} (${snapshot.config.hotkey_toggle_drawer})`}
          >
            {isRight ? (
              <ChevronLeft data-hud-accent className="h-4 w-4" />
            ) : (
              <ChevronRight data-hud-accent className="h-4 w-4" />
            )}
          </button>
        </div>

        {/* Agent Capsules */}
        <div className="flex flex-col items-center gap-2 my-1">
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

        {/* Bottom quick actions + Quota Glow Bar */}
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
            className="w-8 h-1.5 rounded-full bg-slate-800 overflow-hidden"
            title={quota.provider && quota.label
              ? t("quota.rail_meter", { provider: quota.provider, window: quota.label, pct: quotaPct.toFixed(0) })
              : t("rail.budget_hover", { pct: quotaPct.toFixed(0) })}
          >
            <div
              className="h-full rounded-full transition-all duration-300"
              style={{
                width: `${quotaPct}%`,
                backgroundColor: quotaColor,
              }}
            />
          </div>
          <button
            type="button"
            onClick={() => void api.setDockSide(isRight ? "left" : "right")}
            className="flex h-7 w-8 items-center justify-center rounded-lg border border-slate-800 bg-slate-900/80 text-slate-400 hover:border-slate-700 hover:text-slate-200 transition cursor-pointer"
            title={t("rail.switch_dock")}
          >
            <ArrowLeftRight className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </div>
  );
}
