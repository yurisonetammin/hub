import { isPending, useAttentionItems } from "../components/attentionFeed";
import { useMemo, type ReactNode } from "react";
import { api } from "../api";
import { collectRestingAgents } from "../components/usage-meter";
import { useI18n } from "../i18n";
import type { AgentKind } from "../types";
import type { HudSnapshotEx, ScreenHudView } from "../screenTypes";
import { DrawerView } from "./DrawerView";
import {
  NotchAgentRow,
  NotchEarSvg,
  NotchRightWing,
  type BotRenderer,
} from "./NotchWing";

export interface NotchGeometry {
  canvasW: number;
  canvasH: number;
  barX: number;
  barY: number;
  barW: number;
  barH: number;
  panelX: number;
  panelY: number;
  panelW: number;
  panelH: number;
}

export const DEFAULT_NOTCH_GEOMETRY: NotchGeometry = {
  canvasW: 920,
  canvasH: 788,
  barX: 30,
  barY: 0,
  barW: 860,
  barH: 38,
  panelX: 220,
  panelY: 38,
  panelW: 480,
  panelH: 740,
};

export interface NotchSurfaceProps {
  snapshot: HudSnapshotEx;
  screen: ScreenHudView | undefined;
  screenId: string | null;
  light: boolean;
  expanded: boolean;
  glowColor: string;
  pulseCls: string;
  surfaceBg: string;
  borderColor: string;
  arrivalActive?: boolean;
  hudHovered?: boolean;
  focusAgent?: AgentKind | null;
  quotaAgent?: AgentKind | null;
  geometry?: NotchGeometry;
  renderBot?: BotRenderer;
  renderGlow?: (edge: "notch") => ReactNode;
  onMouseEnter: () => void;
  onMouseLeave: () => void;
  onDrawerHover?: (inside: boolean) => void;
  onToggleExpand: () => void;
  onSelectAgent?: (agent: AgentKind) => void;
  onHoverAgent?: (agent: AgentKind | null) => void;
  onClearFocus?: () => void;
  onSwitchSimple: () => void;
}

export function NotchSurface({
  snapshot,
  screen,
  screenId,
  light,
  expanded,
  glowColor,
  pulseCls,
  surfaceBg,
  borderColor,
  arrivalActive = false,
  hudHovered = false,
  focusAgent = null,
  quotaAgent = null,
  geometry = DEFAULT_NOTCH_GEOMETRY,
  renderBot,
  renderGlow,
  onMouseEnter,
  onMouseLeave,
  onDrawerHover,
  onToggleExpand,
  onSelectAgent,
  onHoverAgent,
  onClearFocus,
  onSwitchSimple,
}: NotchSurfaceProps) {
  const { t } = useI18n();
  const cfg = snapshot.config;
  const mergedBubbles = screen?.merge_notch_bubbles ?? true;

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

  const hasHighRisk = attention.some(a => isPending(a) && a.risk === "high") || snapshot.approvals.some((a) => a.risk_level === "high");
  const islandFill =
    cfg.theme === "obsidian"
      ? light
        ? `rgba(245, 245, 247, ${Math.max(0.8, Math.min(0.98, cfg.surface_opacity))})`
        : `rgba(11, 11, 12, ${Math.max(0.84, Math.min(0.98, cfg.surface_opacity))})`
      : surfaceBg;
  const islandOutline =
    cfg.theme === "obsidian"
      ? light
        ? "rgba(0, 0, 0, 0.10)"
        : "rgba(255, 255, 255, 0.14)"
      : borderColor;

  const targetBarW = Math.min(
    Math.min(geometry.canvasW - 32, geometry.barW),
    Math.max(
      340,
      agents.length * ((cfg.mark_size ?? 22) + (cfg.logo_spacing ?? 10) + 28) + 76,
    ),
  );
  const barW = expanded
    ? Math.min(geometry.canvasW - 32, Math.max(targetBarW, geometry.panelW))
    : targetBarW;
  const barLeft = Math.floor((geometry.canvasW - barW) / 2);
  const bubbleStyle = { backgroundColor: islandFill, borderColor: islandOutline };
  const bubbleClass = "h-full items-center rounded-b-[18px] border-x border-b px-3 shadow-2xl backdrop-blur-2xl";

  return (
    <div className="relative h-full w-full">
      {/* Top-center Dynamic Island bar with concave ears */}
      <div
        onMouseEnter={onMouseEnter}
        onMouseLeave={onMouseLeave}
        className="absolute flex items-start justify-center transition-all duration-200 ease-out"
        style={{
          left: Math.max(0, barLeft - 16),
          top: geometry.barY,
          width: barW + 32,
          height: geometry.barH,
        }}
      >
        {mergedBubbles && <NotchEarSvg side="left" fill={islandFill} />}
        <div className="relative h-full flex-1">
          {renderGlow && (
            <div className="pointer-events-none absolute inset-0 z-0">
              {renderGlow("notch")}
            </div>
          )}
          <div
            role="button"
            tabIndex={0}
            data-hud-region={mergedBubbles ? "" : undefined}
            onClick={onToggleExpand}
            onKeyDown={(e) => {
              if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) {
                e.preventDefault();
                onToggleExpand();
              }
            }}
            className={`relative z-10 flex h-full w-full cursor-pointer items-center justify-between gap-2 transition-all duration-200 ${mergedBubbles ? `overflow-hidden ${bubbleClass}` : "px-4"}`}
            style={mergedBubbles ? bubbleStyle : undefined}
            title={t("notch.toggle_hint")}
          >
            {!renderGlow && (
              <span
                className={`pointer-events-none absolute bottom-0 left-5 right-5 h-[2px] rounded-full ${pulseCls}`}
                style={{
                  backgroundColor: glowColor,
                  boxShadow: `0 0 10px ${glowColor}`,
                }}
              />
            )}

            <div className={mergedBubbles ? "contents" : `flex min-w-0 flex-1 ${bubbleClass}`}
              data-hud-region={!mergedBubbles ? "" : undefined} style={!mergedBubbles ? bubbleStyle : undefined}>
            <NotchAgentRow
              agents={agents}
              usageStyle={cfg.usage_style ?? "segments"}
              markSize={cfg.mark_size ?? 22}
              logoSpacing={cfg.logo_spacing ?? 10}
              ringWidth={cfg.ring_width ?? 1.5}
              greyNumbers={Boolean(cfg.grey_numbers)}
              greyNumberOpacity={cfg.grey_number_opacity ?? 0.65}
              light={light}
              livingBots={cfg.living_bots ?? true}
              showBot={(cfg.living_bots ?? true) && (expanded || hudHovered)}
              reducedMotion={cfg.motion_level === "reduced"}
              separatesAgents={Boolean(cfg.separates_agents)}
              focusAgent={focusAgent}
              onSelectAgent={(agent) => {
                onSelectAgent?.(agent);
                if (!expanded) onToggleExpand();
              }}
              onHoverAgent={onHoverAgent}
              renderBot={renderBot}
            />
            </div>

            <div className={mergedBubbles ? "contents" : `flex shrink-0 ${bubbleClass}`}
              data-hud-region={!mergedBubbles ? "" : undefined} style={!mergedBubbles ? bubbleStyle : undefined}>
            <NotchRightWing
              pendingCount={snapshot.approvals.length + attention.filter(isPending).length}
              hasHighRisk={hasHighRisk}
              arrivalActive={arrivalActive}
              dnd={cfg.dnd}
              expanded={expanded}
              light={light}
            />
            </div>
          </div>
        </div>
        {mergedBubbles && <NotchEarSvg side="right" fill={islandFill} />}
      </div>

      {/* Expanded downward Dynamic Island HoverPanel */}
      {expanded && (
        <div
          onMouseEnter={() => {
            if (onDrawerHover) onDrawerHover(true);
            else void api.setHoverState("drawer", true);
          }}
          onMouseLeave={() => {
            if (onDrawerHover) onDrawerHover(false);
            else void api.setHoverState("drawer", false);
          }}
          className="absolute flex flex-col transition-all duration-200 ease-out"
          style={{
            left: geometry.panelX,
            top: geometry.panelY,
            width: geometry.panelW,
            height: geometry.panelH,
          }}
        >
          <DrawerView
            snapshot={snapshot}
            preview={false}
            previewTab={null}
            screenId={screenId}
            reportRegions={false}
            focusAgent={quotaAgent}
            onClearFocus={onClearFocus}
            onSwitchSimple={onSwitchSimple}
          />
        </div>
      )}
    </div>
  );
}
