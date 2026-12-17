import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { useAppearance } from "../appearance";
import { BotMark } from "../components/BotMark";
import { HUDGlow, useArrivalPulse } from "../glow";
import { useI18n } from "../i18n";
import type { AgentKind } from "../types";
import type { HudSnapshotEx } from "../screenTypes";
import {
  clampedNotchGeometry,
  clampedSimpleLayout,
  railIsVertical,
  RAIL_W,
  DRAWER_W,
} from "../screenLayout";
import {
  motionPulseClass,
  resolveGlowColor,
  resolveQuotaColor,
  surfaceBorder,
  surfaceRgba,
} from "../theme";
import { quotaGlowMetric } from "../quota";
import { openedProductIcons } from "../components/usage-meter/openAgents";
import { RailStrip } from "./RailStrip";
import { DrawerView } from "./DrawerView";
import { NotchSurface } from "./NotchSurface";
import { useHudPointer, useHudRegions } from "./useHudRegions";

interface Props {
  snapshot: HudSnapshotEx;
  screenId: string | null;
}

/**
 * One display's whole HUD on a fixed canvas: supports both Simple 4-edge
 * docking (`RailStrip` + inward `DrawerView`) and top-center Dynamic Island
 * (`NotchSurface` + downward expanded panel), including optional per-agent focus
 * when `separates_agents` is enabled.
 */
export function RailView({ snapshot, screenId }: Props) {
  const { t } = useI18n();
  const lastInside = useRef(false);
  const [hoverAgent, setHoverAgent] = useState<AgentKind | null>(null);
  const [pinnedAgent, setPinnedAgent] = useState<AgentKind | null>(null);
  const [hudHovered, setHudHovered] = useState(false);
  const [viewport, setViewport] = useState(() => ({
    w: typeof window !== "undefined" ? window.innerWidth : 1920,
    h: typeof window !== "undefined" ? window.innerHeight : 1080,
  }));

  useEffect(() => {
    const onResize = () => setViewport({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const screen =
    snapshot.screens.find((s) => s.screen_id === screenId) ??
    snapshot.screens.find((s) => s.is_target);
  const hudMode = snapshot.config.hud_mode ?? "simple";
  const side = screen?.dock_side ?? snapshot.config.dock_side;
  const collapsed = screen ? screen.rail_collapsed : snapshot.rail_collapsed;
  const drawerOpen = screen?.drawer_open ?? false;
  const separatesAgents = Boolean(snapshot.config.separates_agents);
  const reducedMotion = snapshot.config.motion_level === "reduced";
  const glowStyle = snapshot.config.glow_style ?? "blur";
  const glowEffect = snapshot.config.glow_effect ?? "breathe";
  const livingBots = snapshot.config.living_bots ?? true;

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") { setPinnedAgent(null); setHoverAgent(null); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const resolvedAppearance = useAppearance(
    snapshot.config.appearance,
    snapshot.config.theme,
  );
  const light = resolvedAppearance === "light";
  const arrival = useArrivalPulse(snapshot);
  const quota = quotaGlowMetric(snapshot);
  const { color: glowColor, shouldPulse } = resolveGlowColor(snapshot, quota.ratio);
  const pulseCls = shouldPulse ? motionPulseClass(snapshot.config.motion_level) : "";
  const quotaPct = Math.min(100, Math.max(0, quota.ratio * 100));
  const quotaColor = resolveQuotaColor(
    quota.ratio,
    snapshot.config.glow_warn_pct,
    snapshot.config.glow_danger_pct,
  );
  const surfaceBg = surfaceRgba(
    snapshot.config.theme,
    snapshot.config.surface_opacity,
    resolvedAppearance,
  );
  const borderColor = surfaceBorder(snapshot.config.theme, resolvedAppearance);
  const motionRootCls = reducedMotion ? "hud-reduced-motion" : "";
  const quotaTitle =
    quota.provider && quota.label
      ? t("quota.rail_meter", {
          provider: quota.provider,
          window: quota.label,
          pct: quotaPct.toFixed(0),
        })
      : t("rail.budget_hover", { pct: quotaPct.toFixed(0) });

  const thisScreenId = screen?.screen_id ?? screenId;
  useHudRegions(thisScreenId, true);
  useHudPointer((pointer) => {
    if (pointer.inside === lastInside.current) return;
    lastInside.current = pointer.inside;
    setHudHovered(pointer.inside);
    void api.setHoverState("rail", pointer.inside);
  });

  const handleMouseEnter = () => {
    setHudHovered(true);
    void api.setHoverState("rail", true);
  };
  const handleMouseLeave = () => {
    setHudHovered(false);
    void api.setHoverState("rail", false);
  };
  const liveAgents = openedProductIcons(snapshot, screen?.agent_filter ?? []);
  useEffect(() => {
    if (pinnedAgent && !liveAgents.includes(pinnedAgent)) setPinnedAgent(null);
    if (hoverAgent && !liveAgents.includes(hoverAgent)) setHoverAgent(null);
  }, [snapshot.active_agents, pinnedAgent, hoverAgent, screen?.agent_filter]);
  const handleHoverAgent = (agent: AgentKind | null) => {
    if (!separatesAgents) return;
    setHoverAgent(agent);
  };
  const handleSelectAgent = (agent: AgentKind) => {
    setPinnedAgent((current) => (current === agent ? null : agent));
  };
  const markedAgent = pinnedAgent ?? (separatesAgents ? hoverAgent : null);

  const renderBot = (p: {
    agent: HudSnapshotEx["sessions"][number]["agent"];
    mark?: string;
    status: HudSnapshotEx["sessions"][number]["status"];
    size: number;
    activity?: string;
    hasActiveTools?: boolean;
  }) => (
    <BotMark
      agent={p.agent}
      mark={p.mark}
      status={p.status}
      size={p.size}
      enabled={livingBots}
      reducedMotion={reducedMotion}
      activity={p.activity}
      hasActiveTools={p.hasActiveTools}
      theme={resolvedAppearance}
    />
  );

  if (hudMode === "notch") {
    const geometry = clampedNotchGeometry(viewport.w, viewport.h);

    return (
      <div className={`relative h-full w-full ${motionRootCls}`}>
        <NotchSurface
          snapshot={snapshot}
          screen={screen}
          screenId={thisScreenId}
          light={light}
          expanded={drawerOpen}
          glowColor={glowColor}
          pulseCls={pulseCls}
          surfaceBg={surfaceBg}
          borderColor={borderColor}
          arrivalActive={arrival.pulseSeq > 0}
          hudHovered={hudHovered}
          focusAgent={markedAgent}
          quotaAgent={pinnedAgent}
          geometry={geometry}
          renderBot={renderBot}
          renderGlow={(edge) => (
            <HUDGlow
              style={glowStyle}
              effect={glowEffect}
              color={glowColor}
              secondaryColor={quotaColor}
              active={shouldPulse}
              reducedMotion={reducedMotion}
              pulseSeq={arrival.pulseSeq}
              pulseOrigin={arrival.pulseOrigin}
              pulseColor={arrival.pulseColor}
              edge={edge}
              radius={18}
            />
          )}
          onMouseEnter={handleMouseEnter}
          onMouseLeave={handleMouseLeave}
          onDrawerHover={(inside) => {
            setHudHovered(inside);
            void api.setHoverState("drawer", inside);
          }}
          onToggleExpand={() => void api.setDrawerVisible(!drawerOpen)}
          onSelectAgent={handleSelectAgent}
          onHoverAgent={handleHoverAgent}
          onClearFocus={() => setPinnedAgent(null)}
          onSwitchSimple={() => void api.setHudMode("simple")}
        />
      </div>
    );
  }

  const layout = clampedSimpleLayout(side, viewport.w, viewport.h);

  if (collapsed) {
    return (
      <div className={`relative h-full w-full ${motionRootCls}`}>
        <div
          data-hud-region
          onMouseEnter={handleMouseEnter}
          onMouseLeave={handleMouseLeave}
          className={`absolute flex items-center justify-center ${
            railIsVertical(side)
              ? `top-1/2 -translate-y-1/2 h-28 w-3 ${side === "left" ? "left-0" : "right-0"}`
              : `left-1/2 -translate-x-1/2 w-28 h-3 ${side === "top" ? "top-0" : "bottom-0"}`
          }`}
        >
          <div
            className={`rounded-full transition-opacity duration-200 ${pulseCls} ${
              railIsVertical(side) ? "h-16 w-[6px]" : "w-16 h-[6px]"
            }`}
            style={{
              backgroundColor: glowColor,
              boxShadow: `0 0 14px ${glowColor}`,
            }}
          />
        </div>
      </div>
    );
  }

  return (
    <div className={`relative h-full w-full ${motionRootCls}`}>
      {/* The resting rail strip at the screen edge */}
      <div
        onMouseEnter={handleMouseEnter}
        onMouseLeave={handleMouseLeave}
        className="absolute"
        style={{
          left: layout.railX,
          top: layout.railY,
          width: layout.railW,
          height: layout.railH,
        }}
      >
        <RailStrip
          snapshot={snapshot}
          screen={screen}
          light={light}
          glowColor={glowColor}
          pulseCls={pulseCls}
          quotaColor={quotaColor}
          quotaPct={quotaPct}
          quotaTitle={quotaTitle}
          surfaceBg={surfaceBg}
          borderColor={borderColor}
          glowActive={shouldPulse}
          pulseSeq={arrival.pulseSeq}
          pulseOrigin={arrival.pulseOrigin}
          pulseColor={arrival.pulseColor}
          hudHovered={hudHovered}
          expanded={drawerOpen}
          focusAgent={markedAgent}
          onSelectAgent={handleSelectAgent}
          onHoverAgent={handleHoverAgent}
          renderBot={renderBot}
        />
      </div>

      {/* The expanded HoverPanel grown inward from the rail */}
      {drawerOpen && (
        <div
          onMouseEnter={() => {
            setHudHovered(true);
            void api.setHoverState("drawer", true);
          }}
          onMouseLeave={() => {
            setHudHovered(false);
            void api.setHoverState("drawer", false);
          }}
          className="absolute"
          style={{
            left: layout.drawerX,
            top: layout.drawerY,
            width: layout.drawerW,
            height: layout.drawerH,
          }}
        >
          <DrawerView
            snapshot={snapshot}
            preview={false}
            previewTab={null}
            screenId={thisScreenId}
            reportRegions={false}
            focusAgent={pinnedAgent}
            onClearFocus={() => setPinnedAgent(null)}
          />
        </div>
      )}
      <span className="hidden" data-hud-canvas={RAIL_W + DRAWER_W} />
    </div>
  );
}
