import { useEffect, useRef, useState } from "react";
import {
  ArrowLeftRight,
  Bell,
  BellOff,
  PanelRight,
  Pin,
  PinOff,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { api } from "../api";
import { useAppearance } from "../appearance";
import { AgentToolsButton } from "../components/AgentToolsPanel";
import { DesignReview, useHudLayout } from "../components/HudDesign";
import { HoverPanel, getPanelPalette } from "../components/panel";
import { useI18n } from "../i18n";
import { playChime } from "../sound";
import { surfaceBorder, surfaceRgba } from "../theme";
import type { AgentKind } from "../types";
import type { HudSnapshotEx } from "../screenTypes";
import { useDrawerFocus } from "./useDrawerFocus";
import { useHudRegions } from "./useHudRegions";

interface Props {
  snapshot: HudSnapshotEx;
  preview?: boolean;
  previewTab?: string | null;
  screenId?: string | null;
  reportRegions?: boolean;
  focusAgent?: AgentKind | null;
  onClearFocus?: () => void;
  onSwitchSimple?: () => void;
}

/**
 * Expanded HUD surface rendering the Agent HUD 0.7.1 `HoverPanel`:
 * frosted glass container, prominent pending approvals/interactions at top,
 * configurable modular bento cards, minimal 3-part footer, and unobtrusive
 * pin/hide/DND/sound/agent-tools controls.
 */
export function DrawerView({
  snapshot,
  preview = false,
  screenId,
  reportRegions = true,
  focusAgent = null,
  onClearFocus,
  onSwitchSimple,
}: Props) {
  useDrawerFocus(!preview);
  const { t } = useI18n();
  const layout = useHudLayout();
  const [toast, setToast] = useState<string | null>(null);
  const cfgRef = useRef(snapshot.config);
  cfgRef.current = snapshot.config;

  const showToast = (msg: string) => {
    setToast(msg);
    window.setTimeout(() => {
      setToast((cur) => (cur === msg ? null : cur));
    }, 3600);
  };

  useEffect(() => {
    if (preview) return;
    let unlistenNotify: (() => void) | undefined;
    let unlistenToast: (() => void) | undefined;
    void api
      .subscribeNotify((ev) => {
        if (ev.kind === "quota_early_reset" && !cfgRef.current.dnd) {
          showToast(`${ev.title} · ${ev.body}`);
        }
        if (cfgRef.current.sound_enabled && !cfgRef.current.dnd) {
          playChime(ev.kind, ev.high_risk);
        }
      })
      .then((fn) => {
        unlistenNotify = fn;
      });
    void api.subscribeToast((msg) => showToast(msg)).then((fn) => {
      unlistenToast = fn;
    });
    return () => {
      unlistenNotify?.();
      unlistenToast?.();
    };
  }, [preview]);

  useEffect(() => {
    if (preview) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.key === "Escape" &&
        !document.querySelector("dialog[open]") &&
        !cfgRef.current.drawer_pinned &&
        !(document.activeElement instanceof HTMLInputElement) &&
        !(document.activeElement instanceof HTMLTextAreaElement)
      ) {
        void api.setDrawerVisible(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [preview]);

  const handleJump = async (sessionId: string) => {
    try {
      const title = await api.jumpToSession(sessionId);
      showToast(t("interaction.returned", { title }));
      return true;
    } catch (err) {
      showToast(String(err));
      return false;
    }
  };

  const handleRefresh = async () => {
    try {
      const updated = await api.refreshAccountQuotas();
      const okCount = updated.accounts.filter((a) => a.status === "ok").length;
      showToast(t("quota.toast_refreshed", { count: okCount }));
    } catch (err) {
      showToast(t("quota.toast_fail", { err: String(err) }));
    }
  };

  const resolvedAppearance = useAppearance(
    snapshot.config.appearance,
    snapshot.config.theme,
  );
  const light = resolvedAppearance === "light";
  const colors = getPanelPalette(light);
  const isRight = snapshot.config.dock_side === "right";
  const isNotch = (snapshot.config.hud_mode ?? "simple") === "notch";
  const screen = snapshot.screens.find((s) => s.screen_id === screenId);

  const panelBg =
    snapshot.config.theme === "obsidian"
      ? light
        ? `rgba(245, 245, 247, ${Math.max(0.84, Math.min(0.98, snapshot.config.surface_opacity))})`
        : `rgba(24, 24, 26, ${Math.max(0.84, Math.min(0.98, snapshot.config.surface_opacity))})`
      : surfaceRgba(
          snapshot.config.theme,
          snapshot.config.surface_opacity,
          resolvedAppearance,
        );
  const panelBorder =
    snapshot.config.theme === "obsidian"
      ? light
        ? "rgba(0, 0, 0, 0.10)"
        : "rgba(255, 255, 255, 0.12)"
      : surfaceBorder(snapshot.config.theme, resolvedAppearance);

  const motionRootCls =
    snapshot.config.motion_level === "reduced" ? "hud-reduced-motion" : "";

  useHudRegions(screenId ?? null, !preview && reportRegions);

  const utilityBtnCls =
    "inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-md border-0 bg-transparent transition-opacity hover:opacity-100";

  return (
    <div
      onMouseEnter={() => void api.setHoverState("drawer", true)}
      onMouseLeave={() => void api.setHoverState("drawer", false)}
      className={`h-full w-full p-1 ${motionRootCls}`}
    >
      <div
        data-hud-region
        className="flex h-full w-full flex-col overflow-hidden rounded-2xl border shadow-2xl backdrop-blur-2xl transition-colors duration-200"
        style={{
          backgroundColor: panelBg,
          borderColor: panelBorder,
          color: colors.text,
        }}
      >
        {/* Compact translucent top utility strip */}
        <div
          className="flex shrink-0 items-center justify-between gap-2 px-3 py-1.5"
          style={{ boxShadow: `inset 0 -1px 0 ${colors.divider}` }}
        >
          <div className="flex min-w-0 items-center gap-1.5">
            <span
              className="text-[11.5px] font-semibold tracking-tight"
              style={{ color: colors.text }}
            >
              Agent HUD
            </span>
            {snapshot.approvals.length > 0 && (
              <span className="hud-tabular rounded-full bg-amber-500/20 px-1.5 py-0.2 text-[10px] font-semibold text-amber-400">
                {t("rail.pending_count", { count: snapshot.approvals.length })}
              </span>
            )}
            {layout.caption && (
              <span
                className="truncate text-[10.5px]"
                data-hud-accent
                style={{ color: colors.secondary }}
              >
                {layout.caption}
              </span>
            )}
          </div>

          <div className="flex items-center gap-0.5">
            {!preview && <AgentToolsButton />}
            <button
              type="button"
              onClick={() =>
                void api.setDrawerPinned(!snapshot.config.drawer_pinned)
              }
              className={utilityBtnCls}
              style={{
                color: snapshot.config.drawer_pinned
                  ? colors.accent
                  : colors.secondary,
                opacity: snapshot.config.drawer_pinned ? 1 : 0.78,
              }}
              title={t(
                snapshot.config.drawer_pinned ? "drawer.pin_on" : "drawer.pin_off",
              )}
            >
              {snapshot.config.drawer_pinned ? (
                <Pin className="h-3.5 w-3.5" />
              ) : (
                <PinOff className="h-3.5 w-3.5" />
              )}
            </button>
            <button
              type="button"
              onClick={() =>
                void api.updateHudSettings({
                  sound_enabled: !snapshot.config.sound_enabled,
                })
              }
              className={utilityBtnCls}
              style={{
                color: snapshot.config.sound_enabled
                  ? colors.secondary
                  : colors.tertiary,
                opacity: snapshot.config.sound_enabled ? 0.85 : 0.55,
              }}
              title={t("rules.sound")}
            >
              {snapshot.config.sound_enabled ? (
                <Volume2 className="h-3.5 w-3.5" />
              ) : (
                <VolumeX className="h-3.5 w-3.5" />
              )}
            </button>
            <button
              type="button"
              onClick={() => void api.toggleDnd()}
              className={utilityBtnCls}
              style={{
                color: snapshot.config.dnd ? colors.warningText : colors.secondary,
                opacity: snapshot.config.dnd ? 1 : 0.78,
              }}
              title={t(snapshot.config.dnd ? "drawer.dnd_on" : "drawer.dnd_off")}
            >
              {snapshot.config.dnd ? (
                <BellOff className="h-3.5 w-3.5" />
              ) : (
                <Bell className="h-3.5 w-3.5" />
              )}
            </button>
            {isNotch && onSwitchSimple ? (
              <button
                type="button"
                onClick={onSwitchSimple}
                className={utilityBtnCls}
                style={{ color: colors.secondary, opacity: 0.78 }}
                title={t("notch.switch_simple")}
              >
                <PanelRight className="h-3.5 w-3.5" />
              </button>
            ) : (
              <button
                type="button"
                onClick={() => void api.setDockSide(isRight ? "left" : "right")}
                className={utilityBtnCls}
                style={{ color: colors.secondary, opacity: 0.78 }}
                title={t("drawer.switch_dock")}
              >
                <ArrowLeftRight className="h-3.5 w-3.5" />
              </button>
            )}
            <button
              type="button"
              onClick={() => void api.setDrawerVisible(false)}
              className={utilityBtnCls}
              style={{ color: colors.secondary, opacity: 0.78 }}
              title={t("drawer.close")}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        {!preview && <DesignReview />}

        {toast && (
          <div
            className="mx-2.5 mt-2 rounded-lg px-2.5 py-1.5 text-[11px] break-all"
            style={{
              background: colors.selected,
              color: colors.text,
              boxShadow: `inset 0 0 0 1px ${colors.divider}`,
            }}
          >
            {toast}
          </div>
        )}

        {/* Primary Agent HUD 0.7.1 HoverPanel */}
        <HoverPanel
          snapshot={snapshot}
          focusAgent={focusAgent}
          agentFilter={screen?.agent_filter}
          light={light}
          preview={preview}
          onClearFocus={onClearFocus}
          onJump={handleJump}
          onError={showToast}
          onOpenSettings={
            preview ? undefined : () => void api.openSettingsWindow()
          }
          onOpenStats={
            preview ? undefined : (tab) => void api.openStatisticsWindow(tab)
          }
          onRefresh={preview ? undefined : handleRefresh}
        />
      </div>
    </div>
  );
}
