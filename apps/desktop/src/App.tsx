import { useEffect, useState } from "react";
import { api } from "./api";
import { I18nProvider } from "./i18n";
import type { HudSnapshot } from "./types";
import { DrawerView } from "./windows/DrawerView";
import { RailView } from "./windows/RailView";

const INITIAL_SNAPSHOT: HudSnapshot = {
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
    language: "system",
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
  hotkeys: [],
};

export function App() {
  const [snapshot, setSnapshot] = useState<HudSnapshot>(INITIAL_SNAPSHOT);
  const view = new URLSearchParams(window.location.search).get("view") || "rail";

  useEffect(() => {
    let unlisten: (() => void) | undefined;

    void api.getSnapshot().then(setSnapshot).catch(() => {});
    void api.subscribeSnapshot(setSnapshot).then((fn) => {
      unlisten = fn;
    });

    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  return (
    <I18nProvider language={snapshot.config.language}>
      {view === "drawer" ? (
        <DrawerView snapshot={snapshot} />
      ) : (
        <RailView snapshot={snapshot} />
      )}
    </I18nProvider>
  );
}
