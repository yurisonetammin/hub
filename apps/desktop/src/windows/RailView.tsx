import { useRef } from "react";
import { api } from "../api";
import { useI18n } from "../i18n";
import type { HudSnapshotEx } from "../screenTypes";
import {
  canvasLayout,
  railIsVertical,
  RAIL_W,
  DRAWER_W,
  DRAWER_H,
} from "../screenLayout";
import { motionPulseClass, resolveGlowColor, resolveQuotaColor, surfaceRgba, THEME_PRESETS } from "../theme";
import { quotaGlowMetric } from "../quota";
import { RailStrip } from "./RailStrip";
import { DrawerView } from "./DrawerView";
import { useHudPointer, useHudRegions } from "./useHudRegions";

interface Props {
  snapshot: HudSnapshotEx;
  screenId: string | null;
}

/**
 * One display's whole HUD on a fixed canvas: the rail hugs the screen edge
 * and the drawer grows inward from it in-page, so expanding either is a page
 * repaint instead of a window move WebView2 would chase with a stale frame.
 * Collapsed, only the edge peek strip is interactive (and the only
 * accepted-input region).
 */
export function RailView({ snapshot, screenId }: Props) {
  const { t } = useI18n();
  const lastInside = useRef(false);

  const screen =
    snapshot.screens.find((s) => s.screen_id === screenId) ??
    snapshot.screens.find((s) => s.is_target);
  const side = screen?.dock_side ?? snapshot.config.dock_side;
  const collapsed = screen ? screen.rail_collapsed : snapshot.rail_collapsed;
  const drawerOpen = screen?.drawer_open ?? false;

  const quota = quotaGlowMetric(snapshot);
  const { color: glowColor, shouldPulse } = resolveGlowColor(snapshot, quota.ratio);
  const pulseCls = shouldPulse ? motionPulseClass(snapshot.config.motion_level) : "";
  const quotaPct = Math.min(100, Math.max(0, quota.ratio * 100));
  const quotaColor = resolveQuotaColor(
    quota.ratio,
    snapshot.config.glow_warn_pct,
    snapshot.config.glow_danger_pct
  );
  const themeTokens = THEME_PRESETS[snapshot.config.theme] ?? THEME_PRESETS.obsidian;
  const surfaceBg = surfaceRgba(snapshot.config.theme, snapshot.config.surface_opacity);
  const motionRootCls = snapshot.config.motion_level === "reduced" ? "hud-reduced-motion" : "";
  const quotaTitle = quota.provider && quota.label
    ? t("quota.rail_meter", { provider: quota.provider, window: quota.label, pct: quotaPct.toFixed(0) })
    : t("rail.budget_hover", { pct: quotaPct.toFixed(0) });

  const thisScreenId = screen?.screen_id ?? screenId;
  useHudRegions(thisScreenId, true);
  useHudPointer((pointer) => {
    if (pointer.inside === lastInside.current) return;
    lastInside.current = pointer.inside;
    void api.setHoverState("rail", pointer.inside);
  });

  const handleMouseEnter = () => void api.setHoverState("rail", true);
  const handleMouseLeave = () => void api.setHoverState("rail", false);
  const layout = canvasLayout(side);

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
      {/* The rail strip, at the screen edge */}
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
          glowColor={glowColor}
          pulseCls={pulseCls}
          quotaColor={quotaColor}
          quotaPct={quotaPct}
          quotaTitle={quotaTitle}
          surfaceBg={surfaceBg}
          borderColor={themeTokens.border}
        />
      </div>

      {/* The drawer, grown inward from the rail in the same window */}
      {drawerOpen && (
        <div
          className="absolute"
          style={{
            left: layout.drawerX,
            top: layout.drawerY,
            width: DRAWER_W,
            height: DRAWER_H,
          }}
        >
          <DrawerView snapshot={snapshot} preview={false} previewTab={null} screenId={thisScreenId} reportRegions={false} />
        </div>
      )}
      <span className="hidden" data-hud-canvas={RAIL_W + DRAWER_W} />
    </div>
  );
}
