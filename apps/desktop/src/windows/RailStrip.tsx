import { isPending, useAttentionItems } from "../components/attentionFeed";
import { useMemo, useRef, type ReactNode } from "react";
import {
  ArrowLeftRight,
  BellOff,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  GripHorizontal,
  GripVertical,
  PanelTop,
} from "lucide-react";
import { api } from "../api";
import { ClipboardOffer } from "../components/ClipboardOffer";
import {
  AgentUsageMark,
  collectRestingAgents,
} from "../components/usage-meter";
import { HUDGlow, type PulseOrigin } from "../glow";
import { useI18n } from "../i18n";
import type { AgentKind, HudSnapshot, SessionStatus } from "../types";
import type { ScreenHudView } from "../screenTypes";
import { nextDockSide } from "../screenLayout";
import { surfaceRgba } from "../theme";
import { DOCK_OPACITY_MAX, DOCK_OPACITY_MIN, useDockOpacity } from "./settings/display/dockOpacity";

interface Props {
  snapshot: HudSnapshot;
  screen: ScreenHudView | undefined;
  light: boolean;
  glowColor: string;
  pulseCls: string;
  quotaColor: string;
  quotaPct: number;
  quotaTitle: string;
  surfaceBg: string;
  borderColor: string;
  glowActive?: boolean;
  pulseSeq?: number;
  pulseOrigin?: PulseOrigin;
  pulseColor?: string;
  hudHovered?: boolean;
  expanded?: boolean;
  focusAgent?: AgentKind | null;
  onSelectAgent?: (agent: AgentKind) => void;
  onHoverAgent?: (agent: AgentKind | null) => void;
  renderBot?: (props: {
    agent: AgentKind;
    mark?: string;
    status: SessionStatus;
    size: number;
    activity?: string;
    hasActiveTools?: boolean;
  }) => ReactNode;
}

/**
 * Simple mode resting HUD bar (horizontal or vertical pill) matching Agent HUD 0.7.1:
 * renders all visible agents with `AgentUsageMark` (rings/segments/bars/numbers),
 * configurable `mark_size` & `logo_spacing`, optional `separates_agents` focus,
 * WebGPU edge glow, arrival pulse, drag handle, and edge docking.
 */
export function RailStrip({
  snapshot,
  screen,
  light,
  glowColor,
  quotaColor,
  quotaTitle,
  surfaceBg,
  borderColor,
  glowActive = false,
  pulseSeq = 0,
  pulseOrigin = "right",
  pulseColor,
  hudHovered = false,
  expanded = false,
  focusAgent = null,
  onSelectAgent,
  onHoverAgent,
  renderBot,
}: Props) {
  const { t } = useI18n();
  const [dockOpacity] = useDockOpacity();
  const cfg = snapshot.config;
  const side = screen?.dock_side ?? cfg.dock_side;
  const horizontal = side === "top" || side === "bottom";
  const glowStyle = cfg.glow_style ?? "blur";
  const glowEffect = cfg.glow_effect ?? "breathe";
  const reducedMotion = cfg.motion_level === "reduced";
  const livingBots = cfg.living_bots ?? true;
  const usageStyle = cfg.usage_style ?? "segments";
  const ringWidth = cfg.ring_width ?? 1.5;
  const separates = Boolean(cfg.separates_agents);

  const press = useRef<{ x: number; y: number } | null>(null);
  const attention = useAttentionItems();
  const agents = useMemo(
    () =>
      collectRestingAgents(snapshot, {
        pending: attention.filter(isPending),
        agentFilter: screen?.agent_filter ?? [],
        light,
      }),
    [snapshot, screen?.agent_filter, light, attention],
  );

  // Clamp mark size cleanly to the resting bar's cross-axis so marks never clip.
  const rawSize = cfg.mark_size ?? 22;
  const markSize = horizontal
    ? Math.max(18, Math.min(34, rawSize))
    : Math.max(18, Math.min(32, rawSize));
  const markGap = Math.max(2, Math.min(20, cfg.logo_spacing ?? 10));

  const edgeRoundClass = horizontal
    ? side === "top"
      ? "rounded-b-2xl rounded-t-none border-t-0"
      : "rounded-t-2xl rounded-b-none border-b-0"
    : side === "right"
      ? "rounded-l-2xl rounded-r-none border-r-0"
      : "rounded-r-2xl rounded-l-none border-l-0";

  const handleDragStart = (e: React.PointerEvent) => {
    e.preventDefault();
    void api.dragRailStart().catch(() => {});
  };

  const ExpandIcon = horizontal
    ? side === "top"
      ? ChevronDown
      : ChevronUp
    : side === "right"
      ? ChevronLeft
      : ChevronRight;

  const mutedInk = light ? "#6e6e73" : "#98989d";
  const inheritedFill =
    cfg.theme === "obsidian"
      ? light
        ? `rgba(245, 245, 247, ${Math.max(0.76, Math.min(0.98, cfg.surface_opacity))})`
        : `rgba(11, 11, 12, ${Math.max(0.76, Math.min(0.98, cfg.surface_opacity))})`
      : surfaceBg;
  const pillFill = dockOpacity === null ? inheritedFill : surfaceRgba(
    cfg.theme, dockOpacity, light ? "light" : "dark", [DOCK_OPACITY_MIN, DOCK_OPACITY_MAX],
  );
  const pillOutline =
    cfg.theme === "obsidian"
      ? light
        ? "rgba(0, 0, 0, 0.10)"
        : "rgba(255, 255, 255, 0.14)"
      : borderColor;

  return (
    <div
      data-hud-region
      className={`relative flex ${horizontal ? "flex-row" : "flex-col"} h-full w-full items-center justify-between border py-1.5 px-1.5 shadow-2xl backdrop-blur-2xl transition-all duration-200 ${edgeRoundClass}`}
      style={{
        backgroundColor: pillFill,
        borderColor: pillOutline,
      }}
      title={quotaTitle}
    >
      {/* WebGPU / Canvas2D Edge Glow + Directional Arrival Pulse */}
      <div className="pointer-events-none absolute inset-0 z-0">
        <HUDGlow
          style={glowStyle}
          effect={glowEffect}
          color={glowColor}
          secondaryColor={quotaColor}
          active={glowActive}
          reducedMotion={reducedMotion}
          pulseSeq={pulseSeq}
          pulseOrigin={pulseOrigin}
          pulseColor={pulseColor}
          edge={side}
          radius={16}
        />
      </div>

      {/* Drag grip + expand chevron */}
      <div
        className={`relative z-10 flex shrink-0 ${horizontal ? "flex-row" : "flex-col"} items-center gap-0.5`}
      >
        <button
          type="button"
          onPointerDown={handleDragStart}
          className={`flex items-center justify-center rounded-md transition hover:opacity-100 ${
            horizontal ? "h-6 w-4 cursor-ew-resize" : "h-4 w-6 cursor-ns-resize"
          }`}
          style={{ color: mutedInk, opacity: 0.72 }}
          title={t("rail.drag_hint")}
        >
          {horizontal ? (
            <GripHorizontal className="h-3 w-3" />
          ) : (
            <GripVertical className="h-3 w-3 rotate-90" />
          )}
        </button>

        <button
          type="button"
          onClick={() => void api.setDrawerVisible(true)}
          className="flex h-5 w-5 cursor-pointer items-center justify-center rounded-md transition hover:opacity-100"
          style={{ color: mutedInk, opacity: 0.85 }}
          title={`${t("rail.expand")} (${cfg.hotkey_toggle_drawer})`}
        >
          <ExpandIcon data-hud-accent className="h-3.5 w-3.5" />
        </button>
      </div>

      {/* All visible Agent Usage Marks */}
      <div
        className={`relative z-10 flex min-h-0 min-w-0 flex-1 items-center justify-center overflow-hidden ${
          horizontal ? "flex-row px-1" : "flex-col py-1"
        }`}
        style={{ gap: Math.min(markGap, horizontal ? 12 : 8) }}
      >
        {agents.slice(0, horizontal ? 20 : 10).map((item) => (
          <AgentUsageMark
            key={item.agent}
            agent={item.agent}
            label={item.label}
            items={item.items}
            primaryLabel={item.primaryLabel}
            level={item.level}
            status={item.status}
            waitingCount={item.waiting}
            hasHighRisk={item.hasHighRisk}
            usageStyle={usageStyle}
            markSize={markSize}
            ringWidth={ringWidth}
            greyNumbers={Boolean(cfg.grey_numbers)}
            greyNumberOpacity={cfg.grey_number_opacity ?? 0.65}
            light={light}
            livingBots={livingBots}
            botMark={item.botMark}
            showBot={livingBots && (expanded || hudHovered || item.isWorking)}
            reducedMotion={reducedMotion}
            showNumber={horizontal || usageStyle === "numbers"}
            activity={item.activity}
            hasActiveTools={item.activeTools}
            focused={separates && focusAgent === item.agent}
            title={`${item.label} · ${item.primaryLabel}${item.activity ? ` · ${item.activity}` : ""}`}
            onPointerDown={(event) => { press.current = { x: event.clientX, y: event.clientY }; }}
            onClick={(event) => {
              const start = press.current;
              if (start && Math.hypot(event.clientX - start.x, event.clientY - start.y) > 6) return;
              onSelectAgent?.(item.agent);
              void api.setDrawerVisible(true);
            }}
            onHover={(hovered) => {
              if (separates && onHoverAgent) {
                onHoverAgent(hovered);
              }
            }}
            renderBot={renderBot}
          />
        ))}
      </div>

      {/* Minimal utility actions */}
      <div
        className={`relative z-10 flex shrink-0 ${horizontal ? "flex-row" : "flex-col"} items-center gap-0.5`}
      >
        {cfg.clipboard_watch && <ClipboardOffer />}
        {cfg.dnd && (
          <span
            className="flex h-5 w-5 items-center justify-center rounded-md bg-amber-500/15 text-amber-400"
            title={t("rail.dnd_label")}
          >
            <BellOff className="h-3 w-3" />
          </span>
        )}
        <button
          type="button"
          onClick={() => void api.setHudMode("notch")}
          className="flex h-5 w-5 cursor-pointer items-center justify-center rounded-md transition hover:opacity-100"
          style={{ color: mutedInk, opacity: 0.78 }}
          title={t("rail.switch_notch")}
        >
          <PanelTop className="h-3 w-3" />
        </button>
        <button
          type="button"
          onClick={() => void api.setDockSide(nextDockSide(side))}
          className="flex h-5 w-5 cursor-pointer items-center justify-center rounded-md transition hover:opacity-100"
          style={{ color: mutedInk, opacity: 0.78 }}
          title={t("rail.switch_dock")}
        >
          <ArrowLeftRight className="h-3 w-3" />
        </button>
      </div>
    </div>
  );
}
