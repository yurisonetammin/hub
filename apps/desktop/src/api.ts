import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { HudPointerEvent, InteractiveRegion } from "./screenTypes";
import type {
  AgentKind,
  AntigravityQuotaEngine,
  AppearanceMode,
  ApprovalDecision,
  CustomPrice,
  HeatmapResponse,
  PriceListResponse,
  PriceRegion,
  SessionUsageDetail,
  SessionUsageRef,
  StatisticsQuery,
  StatisticsResponse,
  DockSide,
  E2eHookTestResult,
  GlowEffect,
  GlowMode,
  GlowStyle,
  HealthDiagnostics,
  HookConfigStatus,
  HudMode,
  HudNotificationEvent,
  HudSnapshot,
  LanguagePref,
  MonitorInfoView,
  MotionLevel,
  RailSnapMode,
  RelaySettings,
  SessionStatus,
  ThemePreset,
  VisualConfigPatch,
} from "./types";

export const api = {
  getSnapshot: () => invoke<HudSnapshot>("get_snapshot"),
  refreshAccountQuotas: () => invoke<HudSnapshot>("refresh_account_quotas"),
  setAntigravityQuotaEngine: (engine: AntigravityQuotaEngine) =>
    invoke<HudSnapshot>("set_antigravity_quota_engine", { engine }),
  configureRelay: (host: string, settings: RelaySettings) =>
    invoke<HudSnapshot>("configure_relay", { host, settings }),
  saveManualRelay: (host: string, settings: RelaySettings, apiKey: string | null) =>
    invoke<HudSnapshot>("save_manual_relay", { host, settings, apiKey }),
  removeManualRelay: (host: string) =>
    invoke<HudSnapshot>("remove_manual_relay", { host }),
  openAccountSignIn: (agent: AgentKind) =>
    invoke<void>("open_account_sign_in", { agent }),
  resolveApproval: (approvalId: string, decision: ApprovalDecision) =>
    invoke<boolean>("resolve_approval", { approvalId, decision }),
  attentionDecide: (id: string, expectedRev: number, nonce: string, action: string, fields?: Record<string, unknown>) =>
    invoke<{ phase: string; writes?: number; replay?: boolean }>("hud_attention_decide", { id, expectedRev, nonce, action, fields }),
  attentionSnapshot: () => invoke<{ items: import("./components/attentionFeed").AttentionItem[] }>("hud_attention_snapshot"),
  attentionSeen: (id: string) => invoke<void>("hud_attention_seen", { id }),
  attentionOpen: (id: string) => invoke<void>("hud_attention_open", { id }),
  dismissReplyPreview: (sessionId: string, replyId: string) =>
    invoke<boolean>("dismiss_reply_preview", { sessionId, replyId }),
  jumpToSession: (
    sessionId: string,
    opts?: { agent?: AgentKind; cwd?: string | null },
  ) =>
    invoke<string>("jump_to_session_cmd", {
      sessionId,
      agent: opts?.agent ?? null,
      cwd: opts?.cwd ?? null,
    }),
  setDockSide: (side: DockSide) => invoke<HudSnapshot>("set_dock_side", { side }),
  listMonitors: () => invoke<MonitorInfoView[]>("list_monitors"),
  setMonitorIndex: (index: number) =>
    invoke<HudSnapshot>("set_monitor_index", { index }),
  nudgeRailY: (deltaYPx: number) =>
    invoke<HudSnapshot>("nudge_rail_y", { deltaYPx }),
  snapRailAnchor: (anchor: "top" | "middle" | "bottom") =>
    invoke<HudSnapshot>("snap_rail_anchor", { anchor }),
  setDrawerVisible: (visible: boolean) =>
    invoke<void>("set_drawer_visible", { visible }),
  setDrawerPinned: (pinned: boolean) =>
    invoke<HudSnapshot>("set_drawer_pinned", { pinned }),
  setHoverState: (target: "rail" | "drawer", hovered: boolean) =>
    invoke<void>("set_hover_state", { target, hovered }),
  reportRegions: (regions: InteractiveRegion[], screenId: string | null) =>
    invoke<void>("hud_report_regions", { regions, screenId }),
  setTargetScreen: (screenId: string) =>
    invoke<HudSnapshot>("set_target_screen", { screenId }),
  setScreenEnabled: (screenId: string, enabled: boolean) =>
    invoke<HudSnapshot>("set_screen_enabled", { screenId, enabled }),
  setScreenDockSide: (screenId: string, side: DockSide) =>
    invoke<HudSnapshot>("set_screen_dock_side", { screenId, side }),
  setScreenNotchBubbles: (screenId: string, merged: boolean) =>
    invoke<HudSnapshot>("set_screen_notch_bubbles", { screenId, merged }),
  setHudOnAllScreens: (enabled: boolean) =>
    invoke<HudSnapshot>("set_hud_on_all_screens", { enabled }),
  setScreenAgentFilter: (screenId: string, agents: AgentKind[]) =>
    invoke<HudSnapshot>("set_screen_agent_filter", { screenId, agents }),
  /** Hands rail dragging to the native 16 ms poller; commits on button release. */
  dragRailStart: () => invoke<void>("hud_drag_start"),
  toggleDnd: () => invoke<boolean>("toggle_dnd"),
  updateHudSettings: (settings: {
    sound_enabled?: boolean;
    toast_enabled?: boolean;
    auto_approve_safe?: boolean;
    hide_on_fullscreen?: boolean;
    daily_budget_usd?: number;
    wsl_scan_enabled?: boolean;
    approval_timeout_secs?: number;
  }) =>
    invoke<HudSnapshot>("update_hud_settings", {
      soundEnabled: settings.sound_enabled,
      toastEnabled: settings.toast_enabled,
      autoApproveSafe: settings.auto_approve_safe,
      hideOnFullscreen: settings.hide_on_fullscreen,
      dailyBudgetUsd: settings.daily_budget_usd,
      wslScanEnabled: settings.wsl_scan_enabled,
      approvalTimeoutSecs: settings.approval_timeout_secs,
    }),
  updateAppearance: (settings: {
    theme?: ThemePreset;
    surface_opacity?: number;
    motion_level?: MotionLevel;
    glow_mode?: GlowMode;
    glow_warn_pct?: number;
    glow_danger_pct?: number;
    rail_auto_hide?: boolean;
    rail_snap_mode?: RailSnapMode;
    hud_mode?: HudMode;
    appearance?: AppearanceMode;
    glow_style?: GlowStyle;
    glow_effect?: GlowEffect;
    living_bots?: boolean;
  }) =>
    invoke<HudSnapshot>("update_appearance", {
      theme: settings.theme,
      surfaceOpacity: settings.surface_opacity,
      motionLevel: settings.motion_level,
      glowMode: settings.glow_mode,
      glowWarnPct: settings.glow_warn_pct,
      glowDangerPct: settings.glow_danger_pct,
      railAutoHide: settings.rail_auto_hide,
      railSnapMode: settings.rail_snap_mode,
      hudMode: settings.hud_mode,
      appearance: settings.appearance,
      glowStyle: settings.glow_style,
      glowEffect: settings.glow_effect,
      livingBots: settings.living_bots,
    }),
  updateVisualConfig: (patch: VisualConfigPatch) =>
    invoke<HudSnapshot>("update_hud_visual_config", { patch }),
  setHudMode: (mode: HudMode) =>
    invoke<HudSnapshot>("set_hud_mode", { mode }),
  setAppearance: (appearance: AppearanceMode) =>
    invoke<HudSnapshot>("set_appearance", { appearance }),
  setGlowVisuals: (settings: { glow_style?: GlowStyle; glow_effect?: GlowEffect }) =>
    invoke<HudSnapshot>("set_glow_visuals", {
      style: settings.glow_style ?? null,
      effect: settings.glow_effect ?? null,
    }),
  setLivingBots: (enabled: boolean) =>
    invoke<HudSnapshot>("set_living_bots", { enabled }),
  openSettingsWindow: (section?: string) =>
    invoke<void>("open_settings_window", { section: section ?? null }),
  openStatisticsWindow: (tab?: string) =>
    invoke<void>("open_statistics_window", { tab: tab ?? null }),
  updateHotkeys: (settings: {
    hotkeys_enabled?: boolean;
    hotkey_toggle_drawer?: string;
    hotkey_approve_top?: string;
    hotkey_deny_top?: string;
    hotkey_toggle_dock?: string;
  }) =>
    invoke<HudSnapshot>("update_hotkeys", {
      hotkeysEnabled: settings.hotkeys_enabled,
      hotkeyToggleDrawer: settings.hotkey_toggle_drawer,
      hotkeyApproveTop: settings.hotkey_approve_top,
      hotkeyDenyTop: settings.hotkey_deny_top,
      hotkeyToggleDock: settings.hotkey_toggle_dock,
    }),
  setLanguage: (language: LanguagePref) =>
    invoke<HudSnapshot>("set_language", { language }),
  getAutostartStatus: () => invoke<boolean>("get_autostart_status"),
  setAutostart: (enabled: boolean) =>
    invoke<boolean>("set_autostart", { enabled }),
  revokeSessionRule: (sessionId: string, toolName: string) =>
    invoke<HudSnapshot>("revoke_session_rule", { sessionId, toolName }),
  addGlobalAllowTool: (toolName: string) =>
    invoke<HudSnapshot>("add_global_allow_tool", { toolName }),
  removeGlobalAllowTool: (toolName: string) =>
    invoke<HudSnapshot>("remove_global_allow_tool", { toolName }),
  clearHistory: () => invoke<HudSnapshot>("clear_history"),
  simulateUsageRecord: (agent: AgentKind) =>
    invoke<HudSnapshot>("simulate_usage_record", { agent }),
  exportLedgerCsv: () => invoke<string>("export_ledger_csv"),
  clearLedger: () => invoke<HudSnapshot>("clear_ledger"),
  // Ledger analytics (SQLite-backed)
  ledgerStatistics: (query: StatisticsQuery = {}) =>
    invoke<StatisticsResponse>("ledger_statistics", { query }),
  ledgerSessionUsage: (limit = 60, client?: string) =>
    invoke<SessionUsageRef[]>("ledger_session_usage", { limit, client }),
  ledgerSessionDetail: (agent: AgentKind, sessionId: string) =>
    invoke<SessionUsageDetail | null>("ledger_session_detail", {
      agent,
      sessionId,
    }),
  ledgerHeatmap: () => invoke<HeatmapResponse>("ledger_heatmap"),
  ledgerPriceList: () => invoke<PriceListResponse>("ledger_price_list"),
  setLedgerPricing: (settings: {
    custom_prices?: Record<string, CustomPrice>;
    relay_multipliers?: Record<string, number>;
    price_region?: PriceRegion;
    fx_cny_per_usd?: number;
    ledger_retention_days?: number;
  }) =>
    invoke<HudSnapshot>("set_ledger_pricing", {
      customPrices: settings.custom_prices,
      relayMultipliers: settings.relay_multipliers,
      priceRegion: settings.price_region,
      fxCnyPerUsd: settings.fx_cny_per_usd,
      ledgerRetentionDays: settings.ledger_retention_days,
    }),
  simulateApproval: (agent: AgentKind, highRisk = false) =>
    invoke<void>("simulate_approval", { agent, highRisk }),
  simulateSessionEvent: (agent: AgentKind, status: SessionStatus) =>
    invoke<void>("simulate_session_event", { agent, status }),
  listClientCards: () => invoke<import("./windows/settings/agents/clientModel").ClientCard[]>("list_client_cards"),
  setClientPreference: (id: string, patch: import("./windows/settings/agents/clientModel").ClientPrefPatch) =>
    invoke<import("./windows/settings/agents/clientModel").ClientCard>("set_client_preference", {
      id,
      enabled: patch.enabled,
      live: patch.live,
      notifyDone: patch.notify_done,
      answer: patch.answer,
      autoApprove: patch.auto_approve,
    }),
  refreshClient: (id: string) =>
    invoke<import("./windows/settings/agents/clientModel").ClientCard>("refresh_client", { id }),
  openClient: (id: string) => invoke<void>("open_client", { id }),
  getHookConfigs: () => invoke<HookConfigStatus[]>("get_hook_configs"),
  installHookConfig: (agent: AgentKind) =>
    invoke<HookConfigStatus>("install_hook_config", { agent }),
  uninstallHookConfig: (agent: AgentKind) =>
    invoke<HookConfigStatus>("uninstall_hook_config", { agent }),
  getHealthDiagnostics: () =>
    invoke<HealthDiagnostics>("get_health_diagnostics"),
  runE2eHookTest: (agent: AgentKind) =>
    invoke<E2eHookTestResult>("run_e2e_hook_test", { agent }),
  testToastNotification: () => invoke<void>("test_toast_notification"),
  repositionWindows: () => invoke<void>("reposition_windows"),
  subscribeSnapshot: (cb: (snap: HudSnapshot) => void) =>
    listen<HudSnapshot>("hud://snapshot", (event) => cb(event.payload)),
  /** Quiet-round heartbeat: fires instead of hud://snapshot when no facts changed. */
  subscribeClock: (cb: (generatedAtMs: number) => void) =>
    listen<number>("hud://clock", (event) => cb(event.payload)),
  subscribeNotify: (cb: (ev: HudNotificationEvent) => void) =>
    listen<HudNotificationEvent>("hud://notify", (event) => cb(event.payload)),
  subscribeToast: (cb: (msg: string) => void) =>
    listen<string>("hud://toast", (event) => cb(event.payload)),
  /** Native pointer sample from the click-through poller, for this window. */
  subscribePointer: (cb: (pointer: HudPointerEvent) => void) =>
    listen<HudPointerEvent>("hud://pointer", (event) => cb(event.payload)),
  subscribeSettingsSection: (cb: (section: string) => void) =>
    listen<string>("hud://settings-section", (event) => cb(event.payload)),
  subscribeStatisticsTab: (cb: (tab: string) => void) =>
    listen<string>("hud://statistics-tab", (event) => cb(event.payload)),
};
