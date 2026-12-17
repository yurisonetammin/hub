import { Suspense, lazy, useEffect, useState } from "react";
import { api } from "./api";
import { agentTools } from "./agentToolsApi";
import { useAppearance } from "./appearance";
import { FlightLayer } from "./components/FlightLayer";
import { HudDesignFrame, useHudDesign } from "./components/HudDesign";
import { I18nProvider } from "./i18n";
import type { SessionView } from "./types";
import type { HudSnapshotEx } from "./screenTypes";
import { DrawerView } from "./windows/DrawerView";
import { RailView } from "./windows/RailView";

const SettingsWindow = lazy(() => import("./windows/SettingsWindow"));
const StatisticsWindow = lazy(() => import("./windows/StatisticsWindow"));
const WorkspaceWindow = lazy(() => import("./windows/workspace/WorkspaceWindow"));
const RemoteConsole = lazy(() => import("./windows/remote/RemoteConsole"));

const INITIAL_SNAPSHOT: HudSnapshotEx = {
  sessions: [],
  approvals: [],
  config: {
    dock_side: "right",
    rail_y_ratio: 0.42,
    dnd: false,
    approval_timeout_secs: 60,
    drawer_pinned: false,
    sound_enabled: true,
    toast_enabled: true,
    auto_approve_safe: false,
    global_allow_tools: [],
    monitor_index: 0,
    screen_id: null,
    hud_on_all_screens: false,
    hide_on_fullscreen: true,
    daily_budget_usd: 10.0,
    wsl_bridge_enabled: true,
    wsl_bridge_port: 47831,
    wsl_scan_enabled: false,
    theme: "obsidian",
    surface_opacity: 0.92,
    motion_level: "full",
    glow_mode: "hybrid",
    glow_warn_pct: 70,
    glow_danger_pct: 90,
    rail_auto_hide: false,
    rail_snap_mode: "free",
    hotkeys_enabled: true,
    hotkey_toggle_drawer: "Alt+Shift+H",
    hotkey_approve_top: "Alt+Shift+Y",
    hotkey_deny_top: "Alt+Shift+N",
    hotkey_toggle_dock: "Alt+Shift+S",
    clipboard_watch: false,
    language: "system",
    hud_mode: "simple",
    appearance: "system",
    glow_style: "blur",
    glow_effect: "breathe",
    living_bots: true,
    usage_style: "segments",
    mark_size: 22,
    logo_spacing: 10,
    ring_width: 1.5,
    separates_agents: false,
    grey_numbers: false,
    grey_number_opacity: 0.65,
    shortest_window_first: false,
    panel_density: "normal",
    panel_sections: ["blocks", "tokens", "sessions"],
    panel_show_reset: true,
    agent_order: [],
    quota_display: "used",
    show_messages: true,
    show_requests: true,
    show_agent_flights: true,
  },
  hook_exe_path: null,
  pipe_name: "\\\\.\\pipe\\agent-hud-v1",
  history: [],
  rules: [],
  usage: {
    today_tokens: 0,
    today_cost_usd: 0,
    last_5h_tokens: 0,
    last_5h_cost_usd: 0,
    last_30d_tokens: 0,
    last_30d_cost_usd: 0,
    daily_budget_usd: 10.0,
    budget_ratio: 0,
    daily: [],
    by_agent: [],
    by_model: [],
    by_project: [],
  },
  accounts: [],
  http_bridge_url: null,
  http_bridge_token: null,
  rail_collapsed: false,
  screens: [],
  hotkeys: [],
};

function previewSnapshot(): HudSnapshotEx {
  const now = Date.now();
  const examples: Pick<SessionView, "id" | "agent" | "status" | "model">[] = [
    { id: "preview-1", agent: "codex", status: "running", model: "••••" },
    { id: "preview-2", agent: "claude_code", status: "done" },
  ];
  return {
    ...INITIAL_SNAPSHOT,
    accounts: [{
      id: "preview-quota", agent: "codex", provider: "Codex", account_label: "••••",
      plan: "••••", status: "ok", balance: null, balance_currency: null, note: null,
      updated_at_ms: now,
      windows: [{
        label: "5h", used_pct: 42, remaining_pct: 58, used: null, limit: null,
        unit: null, resets_at_ms: now + 3_600_000,
      }],
    }, {
      id: "preview-balance", agent: "deepseek", provider: "DeepSeek", account_label: "••••",
      plan: null, status: "ok", balance: 12.5, balance_currency: "USD", note: null,
      updated_at_ms: now, windows: [],
    }],
    usage: {
      ...INITIAL_SNAPSHOT.usage,
      today_tokens: 4_200, today_cost_usd: 0.42, last_30d_tokens: 24_800, last_30d_cost_usd: 2.48,
      daily: [3200, 1800, 5200, 3100, 1900, 5400, 4200].map((total, index) => ({
        date: `2026-01-0${index + 1}`, total_tokens: total, input_tokens: total,
        output_tokens: 0, cache_tokens: 0, cost_usd: total / 10_000,
      })),
    },
    sessions: examples.map((session) => ({
      ...session,
      title: "Session ••••",
      activity: "••••••••••••",
      cwd: null,
      pid: null,
      source: "simulated",
      started_at_ms: now,
      updated_at_ms: now,
      pending_approval_count: 0,
    })),
  };
}

function WindowLoadingFallback() {
  return (
    <div
      className="flex h-full w-full items-center justify-center text-xs"
      style={{ backgroundColor: "var(--hud-bg)", color: "var(--hud-text-muted)" }}
    >
      Loading…
    </div>
  );
}

export function App() {
  const query = new URLSearchParams(window.location.search);
  const view = query.get("view") || "rail";
  const preview = view === "hud-preview";
  const isSettings = view === "settings";
  const isStatistics = view === "statistics";
  const drawer = view === "drawer" || (preview && query.get("surface") === "drawer");
  const captureKey = query.get("capture");
  const design = useHudDesign();
  const [serverSnapshot, setSnapshot] = useState<HudSnapshotEx>(() =>
    preview ? previewSnapshot() : INITIAL_SNAPSHOT,
  );

  useEffect(() => {
    if (preview) return;
    let mounted = true;
    let receivedEvent = false;
    const seenAt = { current: 0 };
    const subscriber = api.subscribeSnapshot((snapshot) => {
      receivedEvent = true;
      const at = snapshot.generated_at_ms ?? 0;
      if (at && at < seenAt.current) return;
      if (at) seenAt.current = at;
      if (mounted) setSnapshot(snapshot as unknown as HudSnapshotEx);
    });

    void subscriber.then(() => api.getSnapshot()).then((snapshot) => {
      if (mounted && !receivedEvent) setSnapshot(snapshot as unknown as HudSnapshotEx);
    }).catch(() => {});

    return () => {
      mounted = false;
      void subscriber.then((off) => off()).catch(() => {});
    };
  }, [preview]);

  useEffect(() => {
    if (!preview || !captureKey || !design) return;
    let nextFrame = 0;
    const frame = requestAnimationFrame(() => {
      nextFrame = requestAnimationFrame(() => void agentTools.captureReady(captureKey).catch(() => {}));
    });
    return () => {
      cancelAnimationFrame(frame);
      cancelAnimationFrame(nextFrame);
    };
  }, [preview, captureKey, design]);

  const opacity = design?.layout.surfaceOpacity;
  const snapshot: HudSnapshotEx = opacity == null ? serverSnapshot : {
    ...serverSnapshot,
    config: { ...serverSnapshot.config, surface_opacity: opacity },
  };
  const screenId = query.get("screen");
  const resolvedAppearance = useAppearance(
    snapshot.config.appearance,
    snapshot.config.theme,
  );

  if (view === "remote") {
    return <I18nProvider language={snapshot.config.language}>
      <Suspense fallback={<WindowLoadingFallback />}><RemoteConsole appearance={resolvedAppearance} /></Suspense>
    </I18nProvider>;
  }

  if (view === "workspace") {
    return <I18nProvider language={snapshot.config.language}>
      <Suspense fallback={<WindowLoadingFallback />}><WorkspaceWindow /></Suspense>
    </I18nProvider>;
  }

  if (isSettings) {
    return (
      <I18nProvider language={snapshot.config.language}>
        <Suspense fallback={<WindowLoadingFallback />}>
          <SettingsWindow
            snapshot={snapshot}
            resolvedAppearance={resolvedAppearance}
            initialSection={query.get("section")}
          />
        </Suspense>
      </I18nProvider>
    );
  }

  if (isStatistics) {
    return (
      <I18nProvider language={snapshot.config.language}>
        <Suspense fallback={<WindowLoadingFallback />}>
          <StatisticsWindow
            snapshot={snapshot}
            initialTab={query.get("tab")}
          />
        </Suspense>
      </I18nProvider>
    );
  }

  return (
    <I18nProvider language={snapshot.config.language}>
      <HudDesignFrame design={design} redact={preview}>
        {drawer
          ? <DrawerView snapshot={snapshot} preview={preview} previewTab={query.get("tab")} screenId={screenId} />
          : <RailView snapshot={snapshot} screenId={screenId} />}
        {!preview && snapshot.config.show_agent_flights !== false && <FlightLayer motion={snapshot.config.motion_level} />}
      </HudDesignFrame>
    </I18nProvider>
  );
}
