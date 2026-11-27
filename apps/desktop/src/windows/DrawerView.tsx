import { useEffect, useMemo, useRef, useState } from "react";
import {
  Activity,
  ArrowLeftRight,
  BarChart3,
  Bell,
  BellOff,
  Copy,
  History,
  Keyboard,
  Monitor,
  Palette,
  Pin,
  PinOff,
  Play,
  Plug,
  Plus,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Trash2,
  TriangleAlert,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { api } from "../api";
import { useDrawerFocus } from "./useDrawerFocus";
import { AgentToolsButton } from "../components/AgentToolsPanel";
import { DesignReview, useHudLayout } from "../components/HudDesign";
import { ALL_AGENTS, getAgentMeta } from "../components/AgentBadge";
import { HookAgentsSection } from "../components/HookAgentsSection";
import { InteractionCards } from "../components/InteractionCards";
import { LedgerPanel } from "../components/LedgerPanel";
import { HudPanel } from "../components/HudPanel";
import { SessionRow } from "../components/SessionRow";
import { SystemSettingsSection } from "../components/SystemSettingsSection";
import { useI18n } from "../i18n";
import { playChime } from "../sound";
import { surfaceRgba, THEME_PRESETS } from "../theme";
import type {
  AgentKind,
  ApprovalOutcome,
  GlowMode,
  HealthDiagnostics,
  HookConfigStatus,
  HotkeyAction,
  HudSnapshot,
  MonitorInfoView,
  MotionLevel,
  RailSnapMode,
  SessionView,
  ThemePreset,
} from "../types";

interface Props {
  snapshot: HudSnapshot;
  preview?: boolean;
  previewTab?: string | null;
}

type TabKey = "live" | "ledger" | "hooks" | "rules";

const OUTCOME_CLS: Record<ApprovalOutcome, string> = {
  allowed_once: "bg-emerald-500/15 text-emerald-300 border-emerald-400/30",
  always_allowed: "bg-sky-500/15 text-sky-300 border-sky-400/30",
  auto_allowed_rule: "bg-cyan-500/15 text-cyan-300 border-cyan-400/30",
  denied: "bg-rose-500/15 text-rose-300 border-rose-400/30",
  timed_out_fallback: "bg-amber-500/15 text-amber-300 border-amber-400/30",
  manual_fallback: "bg-slate-500/15 text-slate-300 border-slate-500/30",
};

function formatTime(ms: number): string {
  const d = new Date(ms);
  return d.toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  });
}

function formatKeyEventToShortcut(e: React.KeyboardEvent<HTMLInputElement>): string | null {
  const ignored = ["Control", "Shift", "Alt", "Meta", "Process"];
  if (ignored.includes(e.key)) return null;

  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Win");
  if (mods.length === 0) return null;

  let key = e.key;
  if (key === " ") key = "Space";
  else if (key.length === 1) key = key.toUpperCase();
  else if (key.startsWith("Arrow")) key = key.slice(5);
  return [...mods, key].join("+");
}

export function DrawerView({ snapshot, preview = false, previewTab }: Props) {
  useDrawerFocus(!preview);
  const { t } = useI18n();
  const layout = useHudLayout();
  const [tab, setTab] = useState<TabKey>(() => (["live", "ledger", "hooks", "rules"] as const)
    .find((tab) => preview && tab === previewTab) ?? "live");
  const [filterAgent, setFilterAgent] = useState<AgentKind | "all">("all");
  const [hookConfigs, setHookConfigs] = useState<HookConfigStatus[]>([]);
  const [health, setHealth] = useState<HealthDiagnostics | null>(null);
  const [monitors, setMonitors] = useState<MonitorInfoView[]>([]);
  const [toast, setToast] = useState<string | null>(null);
  const [expandedHook, setExpandedHook] = useState<AgentKind | null>(null);
  const [showAllFilterAgents, setShowAllFilterAgents] = useState(false);
  const [showWslCmd, setShowWslCmd] = useState(false);
  const [newGlobalTool, setNewGlobalTool] = useState("");
  const [runningE2e, setRunningE2e] = useState<AgentKind | null>(null);

  const [hkToggle, setHkToggle] = useState(snapshot.config.hotkey_toggle_drawer);
  const [hkApprove, setHkApprove] = useState(snapshot.config.hotkey_approve_top);
  const [hkDeny, setHkDeny] = useState(snapshot.config.hotkey_deny_top);
  const [hkDock, setHkDock] = useState(snapshot.config.hotkey_toggle_dock);
  const [warnPctInput, setWarnPctInput] = useState(String(snapshot.config.glow_warn_pct));
  const [dangerPctInput, setDangerPctInput] = useState(String(snapshot.config.glow_danger_pct));

  const cfgRef = useRef(snapshot.config);
  cfgRef.current = snapshot.config;

  useEffect(() => {
    setHkToggle(snapshot.config.hotkey_toggle_drawer);
    setHkApprove(snapshot.config.hotkey_approve_top);
    setHkDeny(snapshot.config.hotkey_deny_top);
    setHkDock(snapshot.config.hotkey_toggle_dock);
    setWarnPctInput(String(snapshot.config.glow_warn_pct));
    setDangerPctInput(String(snapshot.config.glow_danger_pct));
  }, [
    snapshot.config.hotkey_toggle_drawer,
    snapshot.config.hotkey_approve_top,
    snapshot.config.hotkey_deny_top,
    snapshot.config.hotkey_toggle_dock,
    snapshot.config.glow_warn_pct,
    snapshot.config.glow_danger_pct,
  ]);

  const showToast = (msg: string) => {
    setToast(msg);
    window.setTimeout(() => {
      setToast((cur) => (cur === msg ? null : cur));
    }, 3800);
  };

  useEffect(() => {
    if (preview) return;
    let unlistenNotify: (() => void) | undefined;
    let unlistenToast: (() => void) | undefined;
    void api
      .subscribeNotify((ev) => {
        if (ev.kind === "quota_early_reset" && !cfgRef.current.dnd) {
          showToast(ev.title + " · " + ev.body);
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
      if (unlistenNotify) unlistenNotify();
      if (unlistenToast) unlistenToast();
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

  const refreshDiagnostics = async () => {
    try {
      const diag = await api.getHealthDiagnostics();
      setHealth(diag);
      setHookConfigs(diag.agents);
    } catch (e) {
      showToast(`诊断刷新失败: ${String(e)}`);
    }
  };

  const refreshMonitors = async () => {
    try {
      const list = await api.listMonitors();
      setMonitors(list);
    } catch {
      // ignore
    }
  };

  useEffect(() => {
    if (preview) return;
    if (tab === "hooks") {
      void refreshDiagnostics();
    } else if (tab === "rules") {
      void refreshMonitors();
      void refreshDiagnostics();
    }
  }, [tab, preview]);

  const latestRequest = snapshot.approvals.at(-1)?.id;
  const latestReply = snapshot.sessions.find((session) => session.reply_preview && !session.reply_preview.dismissed)?.reply_preview?.id;
  useEffect(() => {
    if ((latestRequest || latestReply) && !cfgRef.current.dnd && !preview) setTab("live");
  }, [latestRequest, latestReply, preview]);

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

  const handleInstallHook = async (agent: AgentKind) => {
    try {
      await api.installHookConfig(agent);
      await refreshDiagnostics();
      showToast(t("hooks.toast_installed", { agent: getAgentMeta(agent).label }));
    } catch (err) {
      showToast(String(err));
    }
  };

  const handleUninstallHook = async (agent: AgentKind) => {
    try {
      await api.uninstallHookConfig(agent);
      await refreshDiagnostics();
      showToast(t("hooks.toast_uninstalled", { agent: getAgentMeta(agent).label }));
    } catch (err) {
      showToast(String(err));
    }
  };

  const handleRunE2e = async (agent: AgentKind) => {
    setRunningE2e(agent);
    setTab("live");
    try {
      const res = await api.runE2eHookTest(agent);
      showToast(
        t(res.passed ? "hooks.toast_e2e_ok" : "hooks.toast_e2e_fail", {
          agent: getAgentMeta(agent).label,
          ms: res.elapsed_ms,
          code: res.exit_code,
        })
      );
    } catch (err) {
      showToast(String(err));
    } finally {
      setRunningE2e(null);
    }
  };

  const handleCopy = async (text: string, label: string) => {
    await navigator.clipboard.writeText(text);
    showToast(`${t("hooks.copy_cmd")}: ${label}`);
  };

  const handleAddGlobalRule = async () => {
    const trimmed = newGlobalTool.trim();
    if (!trimmed) return;
    await api.addGlobalAllowTool(trimmed);
    setNewGlobalTool("");
    showToast(`${t("rules.scope_global")}: ${trimmed}`);
  };

  const handleSaveThresholds = async () => {
    const w = Number.parseInt(warnPctInput, 10);
    const d = Number.parseInt(dangerPctInput, 10);
    if (Number.isNaN(w) || Number.isNaN(d)) return;
    await api.updateAppearance({
      glow_warn_pct: w,
      glow_danger_pct: d,
    });
    showToast(t("rules.apply_thresholds"));
  };

  const handleSaveHotkeys = async () => {
    const snap = await api.updateHotkeys({
      hotkey_toggle_drawer: hkToggle,
      hotkey_approve_top: hkApprove,
      hotkey_deny_top: hkDeny,
      hotkey_toggle_dock: hkDock,
    });
    const failed = snap.hotkeys.filter((h) => snap.config.hotkeys_enabled && !h.registered);
    if (failed.length > 0) {
      showToast(`${t("rules.hk_conflict")}: ${failed[0].shortcut}`);
    } else {
      showToast(t("rules.hk_registered"));
    }
  };

  const hotkeyStatusFor = (action: HotkeyAction) =>
    snapshot.hotkeys.find((h) => h.action === action);

  const activeAgentSet = useMemo(
    () => new Set(snapshot.sessions.map((s) => s.agent)),
    [snapshot.sessions]
  );

  const filterCandidates = useMemo(() => {
    const active = ALL_AGENTS.filter((a) => activeAgentSet.has(a));
    if (showAllFilterAgents) return ALL_AGENTS;
    if (active.length > 0) {
      return filterAgent !== "all" && !active.includes(filterAgent)
        ? [...active, filterAgent]
        : active;
    }
    return ALL_AGENTS.slice(0, 7);
  }, [activeAgentSet, showAllFilterAgents, filterAgent]);

  const orderedSessions = useMemo(() => {
    const base =
      filterAgent === "all"
        ? snapshot.sessions
        : snapshot.sessions.filter((s) => s.agent === filterAgent);
    const idSet = new Set(base.map((s) => s.id));
    const childrenByParent = new Map<string, SessionView[]>();
    const roots: SessionView[] = [];
    for (const s of base) {
      if (s.parent_session_id && idSet.has(s.parent_session_id)) {
        const list = childrenByParent.get(s.parent_session_id) ?? [];
        list.push(s);
        childrenByParent.set(s.parent_session_id, list);
      } else {
        roots.push(s);
      }
    }
    const out: Array<{ session: SessionView; indented: boolean }> = [];
    for (const r of roots) {
      out.push({ session: r, indented: false });
      for (const child of childrenByParent.get(r.id) ?? []) {
        out.push({ session: child, indented: true });
      }
    }
    return out;
  }, [snapshot.sessions, filterAgent]);

  const isRight = snapshot.config.dock_side === "right";
  const themeTokens =
    THEME_PRESETS[snapshot.config.theme] ?? THEME_PRESETS.obsidian;
  const surfaceBg = surfaceRgba(
    snapshot.config.theme,
    snapshot.config.surface_opacity
  );
  const motionRootCls =
    snapshot.config.motion_level === "reduced" ? "hud-reduced-motion" : "";

  const wslSnippet = `curl -sS -X POST "${
    snapshot.http_bridge_url ?? "http://127.0.0.1:47831"
  }/ipc" -H "Authorization: Bearer ${
    snapshot.http_bridge_token ?? "<token>"
  }" -H "Content-Type: application/json" -d '{"type":"ping"}'`;

  return (
    <div
      onMouseEnter={() => void api.setHoverState("drawer", true)}
      onMouseLeave={() => void api.setHoverState("drawer", false)}
      className={`h-full w-full p-1 ${motionRootCls}`}
    >
      <div
        className="flex h-full w-full flex-col rounded-2xl border shadow-2xl backdrop-blur-2xl overflow-hidden transition-colors duration-200"
        style={{
          backgroundColor: surfaceBg,
          borderColor: themeTokens.border,
        }}
      >
        <div className="flex items-center justify-between border-b border-slate-800/90 px-3 py-2.5">
          <div className="flex items-center gap-2 min-w-0">
            <div className="flex h-6 w-6 shrink-0 items-center justify-center rounded-lg bg-sky-500/20 text-sky-300 ring-1 ring-sky-400/35">
              <Activity data-hud-accent className="h-3.5 w-3.5" />
            </div>
            <div className="flex items-center gap-1.5 min-w-0">
              <span className="text-xs font-bold tracking-wide text-slate-100">
                Agent HUD
              </span>
              <span data-hud-widget="counts" className="rounded-full bg-slate-800 px-1.5 py-0.2 text-[10px] text-slate-300 tabular-nums">
                {snapshot.sessions.length}
              </span>
              <span
                className="rounded-full border border-slate-700/70 bg-slate-900/90 px-1.5 py-0.2 text-[9.5px] text-slate-400"
                title={t("drawer.ecosystem_tip")}
              >
                {t("drawer.ecosystem_badge")}
              </span>
              {snapshot.approvals.length > 0 && (
                <span className="rounded-full bg-amber-500/20 px-1.5 py-0.2 text-[10px] font-semibold text-amber-300">
                  {t("rail.pending_count", { count: snapshot.approvals.length })}
                </span>
              )}
            </div>
          </div>

          <div className="flex items-center gap-0.5">
            {!preview && <AgentToolsButton />}
            <button
              type="button"
              onClick={() =>
                void api.setDrawerPinned(!snapshot.config.drawer_pinned)
              }
              className={`rounded-lg p-1.5 transition cursor-pointer ${
                snapshot.config.drawer_pinned
                  ? "bg-sky-500/20 text-sky-300"
                  : "text-slate-400 hover:bg-slate-800 hover:text-slate-100"
              }`}
              title={t(snapshot.config.drawer_pinned ? "drawer.pin_on" : "drawer.pin_off")}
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
              className={`rounded-lg p-1.5 transition cursor-pointer ${
                snapshot.config.sound_enabled
                  ? "text-slate-300 hover:bg-slate-800"
                  : "text-slate-500 hover:bg-slate-800"
              }`}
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
              onClick={() => void api.setDockSide(isRight ? "left" : "right")}
              className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-100 transition cursor-pointer"
              title={t("drawer.switch_dock")}
            >
              <ArrowLeftRight className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => void api.toggleDnd()}
              className={`rounded-lg p-1.5 transition cursor-pointer ${
                snapshot.config.dnd
                  ? "bg-amber-500/15 text-amber-300"
                  : "text-slate-400 hover:bg-slate-800 hover:text-slate-100"
              }`}
              title={t(snapshot.config.dnd ? "drawer.dnd_on" : "drawer.dnd_off")}
            >
              {snapshot.config.dnd ? (
                <BellOff className="h-3.5 w-3.5" />
              ) : (
                <Bell className="h-3.5 w-3.5" />
              )}
            </button>
            <button
              type="button"
              onClick={() => void api.setDrawerVisible(false)}
              className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-100 transition cursor-pointer"
              title={t("drawer.close")}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        {layout.caption && <p className="mx-3 mt-1 truncate text-[11px]" data-hud-accent>{layout.caption}</p>}
        <div className="grid grid-cols-4 gap-1 border-b border-slate-800/80 px-2.5 py-1.5 bg-slate-900/40">
          {(
            [
              ["live", t("drawer.tab_live"), Activity],
              ["ledger", t("drawer.tab_ledger"), BarChart3],
              ["hooks", t("drawer.tab_hooks"), Plug],
              ["rules", t("drawer.tab_rules"), ShieldCheck],
            ] as const
          ).slice().sort(([a], [b]) => layout.tabOrder.indexOf(a) - layout.tabOrder.indexOf(b)).map(([key, label, Icon]) => (
            <button
              key={key}
              type="button"
              aria-pressed={tab === key}
              onClick={() => setTab(key)}
              className={`inline-flex items-center justify-center gap-1 rounded-lg py-1.5 text-[11px] font-medium transition cursor-pointer ${
                tab === key
                  ? "bg-slate-800 text-slate-100 shadow-sm"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              <Icon className="h-3.5 w-3.5 shrink-0" />
              {label}
            </button>
          ))}
        </div>

        {!preview && <DesignReview />}
        {toast && (
          <div className="mx-3 mt-2 rounded-lg border border-sky-400/30 bg-sky-500/15 px-2.5 py-1.5 text-[11px] text-sky-200 break-all">
            {toast}
          </div>
        )}

        <div data-hud-content className="flex-1 overflow-y-auto hud-scroll p-3 space-y-3">
          {tab === "live" && (
            <>
              <InteractionCards snapshot={snapshot} onJump={handleJump} onError={showToast} />

              <HudPanel panel="live" sessions={snapshot.sessions} accounts={snapshot.accounts} usage={snapshot.usage} slots={{
                filters: <div data-hud-widget="filters" className="flex flex-wrap items-center gap-1">
                <button
                  type="button"
                  onClick={() => setFilterAgent("all")}
                  className={`shrink-0 rounded-lg px-2 py-1 text-[11px] font-medium transition cursor-pointer ${
                    filterAgent === "all"
                      ? "bg-sky-500/20 text-sky-200 ring-1 ring-sky-400/35"
                      : "bg-slate-900 text-slate-400 hover:text-slate-200"
                  }`}
                >
                  {t("drawer.filter_all")}
                </button>
                {filterCandidates.map((key) => {
                  const count = snapshot.sessions.filter((s) => s.agent === key).length;
                  return (
                    <button
                      key={key}
                      type="button"
                      onClick={() => setFilterAgent(key)}
                      className={`shrink-0 rounded-lg px-2 py-1 text-[11px] font-medium transition cursor-pointer ${
                        filterAgent === key
                          ? "bg-sky-500/20 text-sky-200 ring-1 ring-sky-400/35"
                          : "bg-slate-900 text-slate-400 hover:text-slate-200"
                      }`}
                    >
                      {getAgentMeta(key).label}
                      {count > 0 && (
                        <span className="ml-1 text-[9.5px] opacity-75 tabular-nums">
                          {count}
                        </span>
                      )}
                    </button>
                  );
                })}
                {filterCandidates.length < ALL_AGENTS.length || showAllFilterAgents ? (
                  <button
                    type="button"
                    onClick={() => setShowAllFilterAgents((v) => !v)}
                    className="shrink-0 rounded-lg border border-slate-800 bg-slate-950/70 px-2 py-1 text-[10.5px] text-slate-400 hover:text-slate-200 transition cursor-pointer"
                  >
                    {showAllFilterAgents
                      ? t("drawer.filter_less")
                      : t("drawer.filter_more", {
                          count: ALL_AGENTS.length - filterCandidates.length,
                        })}
                  </button>
                ) : null}
              </div>,
                sessions: <section className="space-y-2">
                {orderedSessions.length > 0 ? (
                  orderedSessions.map(({ session: sess, indented }) => (
                    <SessionRow
                      key={sess.id}
                      session={sess}
                      indented={indented}
                      onJump={handleJump}
                    />
                  ))
                ) : (
                  <div className="rounded-xl border border-dashed border-slate-800 bg-slate-900/40 px-4 py-7 text-center">
                    <div className="text-xs font-medium text-slate-300">
                      {t("live.empty_title")}
                    </div>
                    <p className="mt-1 text-[11px] leading-relaxed text-slate-400">
                      {t("live.empty_desc")}
                    </p>
                    <button
                      type="button"
                      onClick={() => setTab("hooks")}
                      className="mt-3 inline-flex items-center gap-1 rounded-lg bg-sky-500/20 hover:bg-sky-500/30 px-3 py-1.5 text-xs font-medium text-sky-200 ring-1 ring-sky-400/30 transition cursor-pointer"
                    >
                      <Sparkles className="h-3.5 w-3.5" />
                      {t("drawer.tab_hooks")}
                    </button>
                  </div>
                )}
              </section>,
              }} />
            </>
          )}

          {tab === "ledger" && (
            <LedgerPanel
              sessions={snapshot.sessions}
              usage={snapshot.usage}
              accounts={snapshot.accounts ?? []}
              analytics={snapshot.account_analytics}
              relaySettings={snapshot.config.relay_settings}
              warnPct={snapshot.config.glow_warn_pct}
              dangerPct={snapshot.config.glow_danger_pct}
              onToast={showToast}
            />
          )}

          {tab === "hooks" && (
            <>
              <section className="rounded-xl border border-slate-800 bg-slate-900/75 p-3 space-y-2">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-semibold text-slate-100">
                    {t("hooks.health_title")}
                  </span>
                  <button
                    type="button"
                    onClick={() => void refreshDiagnostics()}
                    className="inline-flex items-center gap-1 rounded-md border border-slate-700 bg-slate-800 hover:bg-slate-700 px-2 py-0.5 text-[10.5px] text-slate-200 cursor-pointer"
                  >
                    <RefreshCw className="h-3 w-3" />
                    {t("hooks.refresh")}
                  </button>
                </div>

                <div className="grid grid-cols-3 gap-1.5 text-[10.5px]">
                  <div className="rounded-lg border border-slate-800 bg-slate-950/70 p-2">
                    <div className="text-slate-400">Named Pipe</div>
                    <div className="mt-0.5 font-medium">
                      {health?.pipe_alive ? (
                        <span className="text-emerald-300">
                          {t("hooks.pipe_ok")} ({health.pipe_latency_ms ?? 0}ms)
                        </span>
                      ) : (
                        <span className="text-rose-300">{t("hooks.pipe_fail")}</span>
                      )}
                    </div>
                  </div>
                  <div className="rounded-lg border border-slate-800 bg-slate-950/70 p-2">
                    <div className="text-slate-400">WSL2 HTTP</div>
                    <div className="mt-0.5 font-medium">
                      {health?.http_bridge_alive ? (
                        <span className="text-emerald-300">{t("hooks.wsl_bridge_ok")}</span>
                      ) : (
                        <span className="text-slate-400">{t("hooks.wsl_bridge_off")}</span>
                      )}
                    </div>
                  </div>
                  <div className="rounded-lg border border-slate-800 bg-slate-950/70 p-2">
                    <div className="text-slate-400">Hook EXE</div>
                    <div className="mt-0.5 font-medium">
                      {health?.hook_exe_exists ? (
                        <span className="text-emerald-300">{t("hooks.hook_exe_ok")}</span>
                      ) : (
                        <span className="text-amber-300">{t("hooks.hook_exe_missing")}</span>
                      )}
                    </div>
                  </div>
                </div>

                {health && health.wsl_distros.length > 0 && (
                  <div className="text-[10.5px] text-slate-400">
                    {t("hooks.wsl_running", { list: health.wsl_distros.join(", ") })}
                  </div>
                )}

                <div className="pt-1 border-t border-slate-800/80 flex items-center justify-between">
                  <button
                    type="button"
                    onClick={() => setShowWslCmd((v) => !v)}
                    className="text-[10.5px] text-sky-300 hover:underline cursor-pointer"
                  >
                    {t("hooks.wsl_cmd_toggle")}
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleCopy(wslSnippet, "WSL2")}
                    className="inline-flex items-center gap-1 text-[10.5px] text-slate-300 hover:text-white cursor-pointer"
                  >
                    <Copy className="h-3 w-3" />
                    {t("hooks.copy_cmd")}
                  </button>
                </div>

                {showWslCmd && (
                  <pre className="max-h-24 overflow-auto hud-scroll rounded-lg border border-slate-800 bg-black/55 p-2 font-mono text-[10px] text-slate-300 break-all whitespace-pre-wrap">
                    {wslSnippet}
                  </pre>
                )}
              </section>

              <section className="rounded-xl border border-slate-800 bg-slate-900/70 p-3 space-y-2.5">
                <div>
                  <div className="text-xs font-semibold text-slate-100">
                    {t("hooks.e2e_test")}
                  </div>
                </div>
                <div className="grid grid-cols-2 gap-1.5">
                  {(
                    ["codex", "antigravity", "workbuddy", "claude_code"] as const
                  ).map((agent) => {
                    const meta = getAgentMeta(agent);
                    return (
                      <button
                        key={agent}
                        type="button"
                        disabled={runningE2e !== null}
                        onClick={() => void handleRunE2e(agent)}
                        className={`inline-flex items-center justify-center gap-1 rounded-lg px-2 py-1.5 text-[11px] font-medium ring-1 transition hover:brightness-110 disabled:opacity-50 cursor-pointer ${meta.badgeBg} ${meta.badgeText} ${meta.ring}`}
                      >
                        <Play className="h-3 w-3" />
                        {meta.label}
                      </button>
                    );
                  })}
                </div>

                <div className="pt-1.5 border-t border-slate-800/80 flex items-center justify-between gap-2">
                  <span className="text-[11px] text-slate-400">
                    {t("live.empty_title")}
                  </span>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => {
                        void api.simulateApproval("claude_code", false);
                        setTab("live");
                      }}
                      className="rounded-md border border-slate-700 bg-slate-800 hover:bg-slate-700 px-2 py-1 text-[10.5px] text-slate-200 cursor-pointer"
                    >
                      {t("live.sim_approve")}
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        void api.simulateApproval("codex", true);
                        setTab("live");
                      }}
                      className="inline-flex items-center gap-1 rounded-md border border-rose-500/40 bg-rose-500/15 hover:bg-rose-500/25 px-2 py-1 text-[10.5px] text-rose-200 cursor-pointer"
                    >
                      <TriangleAlert className="h-3 w-3" />
                      {t("live.sim_high_risk")}
                    </button>
                  </div>
                </div>
              </section>

              <HookAgentsSection
                hookConfigs={hookConfigs}
                activeAgents={activeAgentSet}
                expandedHook={expandedHook}
                onToggleExpand={setExpandedHook}
                onCopy={(text, label) => void handleCopy(text, label)}
                onInstall={(agent) => void handleInstallHook(agent)}
                onUninstall={(agent) => void handleUninstallHook(agent)}
              />
            </>
          )}

          {tab === "rules" && (
            <>
              <SystemSettingsSection
                language={snapshot.config.language}
                webviewRecoveries={health?.webview_recoveries ?? 0}
                onToast={showToast}
              />

              {/* Theme, Motion, Glow Thresholds, Edge Snap & Auto-hide */}
              <section className="rounded-xl border border-slate-800 bg-slate-900/75 p-3 space-y-2.5">
                <div className="flex items-center gap-1.5 text-xs font-semibold text-slate-100">
                  <Palette className="h-3.5 w-3.5 text-sky-300" />
                  {t("rules.appearance_title")}
                </div>

                {/* Theme Presets */}
                <div className="grid grid-cols-4 gap-1.5">
                  {(["obsidian", "cyber", "slate", "warm"] as ThemePreset[]).map(
                    (key) => {
                      const t = THEME_PRESETS[key];
                      const active = snapshot.config.theme === key;
                      return (
                        <button
                          key={key}
                          type="button"
                          onClick={() =>
                            void api.updateAppearance({ theme: key })
                          }
                          className={`flex flex-col items-center gap-1 rounded-lg border py-1.5 text-[10.5px] transition cursor-pointer ${
                            active
                              ? "border-sky-400/60 bg-sky-500/15 text-slate-100"
                              : "border-slate-800 bg-slate-950/70 text-slate-400 hover:text-slate-200"
                          }`}
                        >
                          <span
                            className="h-3.5 w-7 rounded-full border border-white/20"
                            style={{ backgroundColor: t.swatch }}
                          />
                          {t.label}
                        </button>
                      );
                    }
                  )}
                </div>

                {/* Surface Opacity */}
                <div className="flex items-center justify-between gap-2 text-[11px]">
                  <span className="text-slate-300">{t("rules.opacity")}</span>
                  <div className="flex items-center gap-2">
                    <input
                      type="range"
                      min={65}
                      max={98}
                      value={Math.round(snapshot.config.surface_opacity * 100)}
                      onChange={(e) =>
                        void api.updateAppearance({
                          surface_opacity: Number(e.target.value) / 100,
                        })
                      }
                      className="w-28 accent-sky-400 cursor-pointer"
                    />
                    <span className="tabular-nums w-8 text-right text-slate-300">
                      {Math.round(snapshot.config.surface_opacity * 100)}%
                    </span>
                  </div>
                </div>

                {/* Motion Level */}
                <div className="flex items-center justify-between gap-2 text-[11px]">
                  <span className="text-slate-300">{t("rules.motion")}</span>
                  <div className="flex items-center gap-1">
                    {(
                      [
                        ["full", t("rules.motion_full")],
                        ["subtle", t("rules.motion_subtle")],
                        ["reduced", t("rules.motion_reduced")],
                      ] as [MotionLevel, string][]
                    ).map(([lvl, label]) => (
                      <button
                        key={lvl}
                        type="button"
                        onClick={() =>
                          void api.updateAppearance({ motion_level: lvl })
                        }
                        className={`rounded-md px-2 py-0.5 text-[10.5px] cursor-pointer ${
                          snapshot.config.motion_level === lvl
                            ? "bg-sky-500/25 text-sky-200 ring-1 ring-sky-400/40"
                            : "bg-slate-800 text-slate-400"
                        }`}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>

                {/* Glow Mode & Threshold Color Band */}
                <div className="pt-2 border-t border-slate-800/70 space-y-2">
                  <div className="flex items-center justify-between gap-2 text-[11px]">
                    <span className="text-slate-300">{t("rules.glow_mode")}</span>
                    <div className="flex items-center gap-1">
                      {(
                        [
                          ["hybrid", t("rules.glow_hybrid")],
                          ["status", t("rules.glow_status")],
                          ["quota", t("rules.glow_quota")],
                        ] as [GlowMode, string][]
                      ).map(([mode, label]) => (
                        <button
                          key={mode}
                          type="button"
                          onClick={() =>
                            void api.updateAppearance({ glow_mode: mode })
                          }
                          className={`rounded-md px-2 py-0.5 text-[10.5px] cursor-pointer ${
                            snapshot.config.glow_mode === mode
                              ? "bg-sky-500/25 text-sky-200 ring-1 ring-sky-400/40"
                              : "bg-slate-800 text-slate-400"
                          }`}
                        >
                          {label}
                        </button>
                      ))}
                    </div>
                  </div>

                  {/* Live 3-Zone Color Band Preview */}
                  <div className="space-y-1">
                    <div className="flex h-2 w-full overflow-hidden rounded-full bg-slate-800">
                      <div
                        className="h-full bg-emerald-400"
                        style={{ width: `${snapshot.config.glow_warn_pct}%` }}
                      />
                      <div
                        className="h-full bg-amber-400"
                        style={{
                          width: `${Math.max(
                            5,
                            snapshot.config.glow_danger_pct -
                              snapshot.config.glow_warn_pct
                          )}%`,
                        }}
                      />
                      <div
                        className="h-full bg-rose-500 flex-1"
                      />
                    </div>
                    <div className="flex items-center justify-between gap-2 text-[10.5px]">
                      <div className="flex items-center gap-1 text-slate-400">
                        <span>{t("rules.glow_warn")}</span>
                        <input
                          type="number"
                          min={20}
                          max={90}
                          value={warnPctInput}
                          onChange={(e) => setWarnPctInput(e.target.value)}
                          className="w-12 rounded border border-slate-700 bg-slate-950 px-1.5 py-0.5 text-[10.5px] text-amber-200"
                        />
                        <span>{t("rules.glow_danger")}</span>
                        <input
                          type="number"
                          min={25}
                          max={100}
                          value={dangerPctInput}
                          onChange={(e) => setDangerPctInput(e.target.value)}
                          className="w-12 rounded border border-slate-700 bg-slate-950 px-1.5 py-0.5 text-[10.5px] text-rose-200"
                        />
                      </div>
                      <button
                        type="button"
                        onClick={() => void handleSaveThresholds()}
                        className="rounded bg-slate-800 hover:bg-slate-700 border border-slate-700 px-2 py-0.5 text-[10.5px] text-slate-200 cursor-pointer"
                      >
                        {t("rules.apply_thresholds")}
                      </button>
                    </div>
                  </div>
                </div>

                {/* Edge Auto-hide & Snap */}
                <div className="pt-2 border-t border-slate-800/70 space-y-2">
                  <div className="flex items-center justify-between gap-2 text-[11px]">
                    <div className="text-slate-200">{t("rules.auto_hide")}</div>
                    <button
                      type="button"
                      onClick={() =>
                        void api.updateAppearance({
                          rail_auto_hide: !snapshot.config.rail_auto_hide,
                        })
                      }
                      className={`rounded-md px-2.5 py-1 text-[10.5px] font-semibold cursor-pointer ${
                        snapshot.config.rail_auto_hide
                          ? "bg-sky-400 text-slate-950"
                          : "bg-slate-800 text-slate-400"
                      }`}
                    >
                      {t(snapshot.config.rail_auto_hide ? "rules.enabled" : "rules.disabled")}
                    </button>
                  </div>

                  <div className="flex items-center justify-between gap-2 text-[11px]">
                    <span className="text-slate-300">{t("rules.snap_mode")}</span>
                    <div className="flex items-center gap-1">
                      {(
                        [
                          ["free", t("rules.snap_free")],
                          ["thirds", t("rules.snap_thirds")],
                        ] as [RailSnapMode, string][]
                      ).map(([mode, label]) => (
                        <button
                          key={mode}
                          type="button"
                          onClick={() =>
                            void api.updateAppearance({ rail_snap_mode: mode })
                          }
                          className={`rounded-md px-2 py-0.5 text-[10.5px] cursor-pointer ${
                            snapshot.config.rail_snap_mode === mode
                              ? "bg-sky-500/25 text-sky-200 ring-1 ring-sky-400/40"
                              : "bg-slate-800 text-slate-400"
                          }`}
                        >
                          {label}
                        </button>
                      ))}
                      {(
                        [
                          ["top", "▲"],
                          ["middle", "●"],
                          ["bottom", "▼"],
                        ] as const
                      ).map(([pos, label]) => (
                        <button
                          key={pos}
                          type="button"
                          onClick={() => void api.snapRailAnchor(pos)}
                          className="rounded-md border border-slate-700 bg-slate-800 hover:bg-slate-700 px-1.5 py-0.5 text-[10.5px] text-slate-200 cursor-pointer"
                        >
                          {label}
                        </button>
                      ))}
                    </div>
                  </div>
                </div>
              </section>

              {/* Global Hotkeys */}
              <section className="rounded-xl border border-slate-800 bg-slate-900/75 p-3 space-y-2.5">
                <div className="flex items-center justify-between">
                  <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-100">
                    <Keyboard className="h-3.5 w-3.5 text-sky-300" />
                    {t("rules.hotkeys_title")}
                  </span>
                  <button
                    type="button"
                    onClick={() =>
                      void api.updateHotkeys({
                        hotkeys_enabled: !snapshot.config.hotkeys_enabled,
                      })
                    }
                    className={`rounded-md px-2.5 py-1 text-[10.5px] font-semibold cursor-pointer ${
                      snapshot.config.hotkeys_enabled
                        ? "bg-emerald-500/85 text-slate-950"
                        : "bg-slate-800 text-slate-400"
                    }`}
                  >
                    {t(snapshot.config.hotkeys_enabled ? "rules.enabled" : "rules.disabled")}
                  </button>
                </div>

                <div className="space-y-1.5">
                  {(
                    [
                      ["toggle_drawer", t("rules.hk_toggle_drawer"), hkToggle, setHkToggle],
                      ["approve_top", t("rules.hk_approve_top"), hkApprove, setHkApprove],
                      ["deny_top", t("rules.hk_deny_top"), hkDeny, setHkDeny],
                      ["toggle_dock", t("rules.hk_toggle_dock"), hkDock, setHkDock],
                    ] as [
                      HotkeyAction,
                      string,
                      string,
                      (v: string) => void
                    ][]
                  ).map(([action, label, value, setter]) => {
                    const st = hotkeyStatusFor(action);
                    return (
                      <div
                        key={action}
                        className="flex items-center justify-between gap-2 text-[11px]"
                      >
                        <span className="text-slate-300 shrink-0">{label}</span>
                        <div className="flex items-center gap-1.5 min-w-0">
                          <input
                            type="text"
                            value={value}
                            onChange={(e) => setter(e.target.value)}
                            onKeyDown={(e) => {
                              const formatted = formatKeyEventToShortcut(e);
                              if (formatted) {
                                e.preventDefault();
                                setter(formatted);
                              }
                            }}
                            placeholder={t("rules.hk_placeholder")}
                            className="w-32 rounded-md border border-slate-700 bg-slate-950 px-2 py-1 font-mono text-[10.5px] text-slate-100 focus:border-sky-400/60 focus:outline-none"
                          />
                          {snapshot.config.hotkeys_enabled && st && (
                            <span
                              className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] ${
                                st.registered
                                  ? "bg-emerald-500/15 text-emerald-300"
                                  : "bg-rose-500/15 text-rose-300"
                              }`}
                              title={st.error ?? t("rules.hk_registered")}
                            >
                              {t(st.registered ? "rules.hk_registered" : "rules.hk_conflict")}
                            </span>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>

                <div className="flex items-center justify-end gap-2 pt-1">
                  <button
                    type="button"
                    onClick={() => void handleSaveHotkeys()}
                    className="shrink-0 rounded-lg bg-sky-500/85 hover:bg-sky-400 px-2.5 py-1 text-[11px] font-semibold text-slate-950 cursor-pointer"
                  >
                    {t("rules.hk_save")}
                  </button>
                </div>
              </section>

              {/* Multi-monitor & Environment */}
              <section className="rounded-xl border border-slate-800 bg-slate-900/75 p-3 space-y-2.5">
                <div className="flex items-center justify-between">
                  <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-100">
                    <Monitor className="h-3.5 w-3.5 text-sky-300" />
                    {t("rules.display_title")}
                  </span>
                  <button
                    type="button"
                    onClick={() => void api.repositionWindows()}
                    className="rounded-md border border-slate-700 bg-slate-800 hover:bg-slate-700 px-2 py-0.5 text-[10.5px] text-slate-200 cursor-pointer"
                  >
                    {t("tray.reposition")}
                  </button>
                </div>

                {monitors.length > 0 && (
                  <div className="space-y-1">
                    {monitors.map((m) => {
                      const active = snapshot.config.monitor_index === m.index;
                      return (
                        <button
                          key={m.index}
                          type="button"
                          onClick={() => void api.setMonitorIndex(m.index)}
                          className={`w-full flex items-center justify-between rounded-lg border px-2.5 py-1.5 text-[11px] transition cursor-pointer ${
                            active
                              ? "border-sky-400/50 bg-sky-500/15 text-sky-100"
                              : "border-slate-800 bg-slate-950/70 text-slate-300 hover:border-slate-700"
                          }`}
                        >
                          <span>
                            {t("rules.monitor_item", { num: m.index + 1, name: m.name })}
                            {m.is_primary ? t("rules.monitor_primary") : ""}
                          </span>
                          <span className="tabular-nums text-[10.5px] text-slate-400">
                            {m.right - m.left}×{m.bottom - m.top} ·{" "}
                            {Math.round(m.dpi_scale * 100)}%
                          </span>
                        </button>
                      );
                    })}
                  </div>
                )}

                <div className="flex items-center justify-between gap-2 text-[11.5px] pt-1.5 border-t border-slate-800/70">
                  <div>
                    <div className="text-slate-200">{t("rules.fullscreen_hide")}</div>
                    <div className="text-[10.5px] text-slate-400">
                      {t("rules.fullscreen_hide_desc")}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() =>
                      void api.updateHudSettings({
                        hide_on_fullscreen: !snapshot.config.hide_on_fullscreen,
                      })
                    }
                    className={`rounded-md px-2.5 py-1 text-[10.5px] font-semibold cursor-pointer ${
                      snapshot.config.hide_on_fullscreen
                        ? "bg-emerald-500/85 text-slate-950"
                        : "bg-slate-800 text-slate-400"
                    }`}
                  >
                    {t(snapshot.config.hide_on_fullscreen ? "rules.enabled" : "rules.disabled")}
                  </button>
                </div>

                <div className="flex items-center justify-between gap-2 text-[11.5px] pt-1.5 border-t border-slate-800/70">
                  <div>
                    <div className="text-slate-200">{t("rules.wsl_scan")}</div>
                    <div className="text-[10.5px] text-slate-400">
                      {t("rules.wsl_scan_desc")}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() =>
                      void api.updateHudSettings({
                        wsl_scan_enabled: !snapshot.config.wsl_scan_enabled,
                      })
                    }
                    className={`rounded-md px-2.5 py-1 text-[10.5px] font-semibold cursor-pointer ${
                      snapshot.config.wsl_scan_enabled
                        ? "bg-sky-400 text-slate-950"
                        : "bg-slate-800 text-slate-400"
                    }`}
                  >
                    {t(snapshot.config.wsl_scan_enabled ? "rules.enabled" : "rules.disabled")}
                  </button>
                </div>
              </section>

              {/* Preferences */}
              <section className="rounded-xl border border-slate-800 bg-slate-900/75 p-3 space-y-2.5">
                <div className="text-xs font-semibold text-slate-100">
                  {t("rules.prefs_title")}
                </div>

                <div className="flex items-center justify-between gap-2 text-[11.5px]">
                  <div>
                    <div className="text-slate-200">{t("rules.sound")}</div>
                    <div className="text-[10.5px] text-slate-400">
                      {t("rules.sound_desc")}
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => playChime("approval_requested", false)}
                      className="rounded-md border border-slate-700 bg-slate-800 hover:bg-slate-700 px-2 py-1 text-[10.5px] text-slate-200 cursor-pointer"
                    >
                      {t("rules.audition")}
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        void api.updateHudSettings({
                          sound_enabled: !snapshot.config.sound_enabled,
                        })
                      }
                      className={`rounded-md px-2.5 py-1 text-[10.5px] font-semibold cursor-pointer ${
                        snapshot.config.sound_enabled
                          ? "bg-emerald-500/85 text-slate-950"
                          : "bg-slate-800 text-slate-400"
                      }`}
                    >
                      {t(snapshot.config.sound_enabled ? "rules.enabled" : "rules.disabled")}
                    </button>
                  </div>
                </div>

                <div className="flex items-center justify-between gap-2 text-[11.5px] pt-2 border-t border-slate-800/70">
                  <div>
                    <div className="text-slate-200">{t("rules.toast")}</div>
                    <div className="text-[10.5px] text-slate-400">
                      {t("rules.toast_desc")}
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => {
                        void api.testToastNotification();
                        showToast(t("rules.toast_sent"));
                      }}
                      className="rounded-md border border-slate-700 bg-slate-800 hover:bg-slate-700 px-2 py-1 text-[10.5px] text-slate-200 cursor-pointer"
                    >
                      {t("rules.test_btn")}
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        void api.updateHudSettings({
                          toast_enabled: !snapshot.config.toast_enabled,
                        })
                      }
                      className={`rounded-md px-2.5 py-1 text-[10.5px] font-semibold cursor-pointer ${
                        snapshot.config.toast_enabled
                          ? "bg-emerald-500/85 text-slate-950"
                          : "bg-slate-800 text-slate-400"
                      }`}
                    >
                      {t(snapshot.config.toast_enabled ? "rules.enabled" : "rules.disabled")}
                    </button>
                  </div>
                </div>

                <div className="flex items-center justify-between gap-2 text-[11.5px] pt-2 border-t border-slate-800/70">
                  <div>
                    <div className="text-slate-200">{t("rules.safe_mode")}</div>
                    <div className="text-[10.5px] text-slate-400">
                      {t("rules.safe_mode_desc")}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() =>
                      void api.updateHudSettings({
                        auto_approve_safe: !snapshot.config.auto_approve_safe,
                      })
                    }
                    className={`rounded-md px-2.5 py-1 text-[10.5px] font-semibold cursor-pointer ${
                      snapshot.config.auto_approve_safe
                        ? "bg-amber-400 text-slate-950"
                        : "bg-slate-800 text-slate-400"
                    }`}
                  >
                    {t(snapshot.config.auto_approve_safe ? "rules.enabled" : "rules.disabled")}
                  </button>
                </div>
              </section>

              {/* Allowlist Rules */}
              <section className="rounded-xl border border-slate-800 bg-slate-900/75 p-3 space-y-2">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-semibold text-slate-100">
                    {t("rules.allowlist_title", { count: snapshot.rules.length })}
                  </span>
                </div>

                <div className="flex items-center gap-1.5">
                  <input
                    type="text"
                    value={newGlobalTool}
                    onChange={(e) => setNewGlobalTool(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        void handleAddGlobalRule();
                      }
                    }}
                    placeholder={t("rules.allowlist_placeholder")}
                    className="flex-1 rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-[11px] text-slate-100 placeholder-slate-500 focus:border-sky-400/60 focus:outline-none"
                  />
                  <button
                    type="button"
                    onClick={() => void handleAddGlobalRule()}
                    className="inline-flex items-center gap-1 rounded-lg bg-sky-500/85 hover:bg-sky-400 px-2.5 py-1.5 text-[11px] font-semibold text-slate-950 cursor-pointer"
                  >
                    <Plus className="h-3.5 w-3.5" />
                    {t("rules.add")}
                  </button>
                </div>

                {snapshot.rules.length > 0 ? (
                  <div className="space-y-1.5">
                    {snapshot.rules.map((rule, idx) => (
                      <div
                        key={`${rule.scope}-${rule.session_id ?? "g"}-${rule.tool_name}-${idx}`}
                        className="flex items-center justify-between gap-2 rounded-lg border border-slate-800 bg-slate-950/70 px-2.5 py-1.5 text-[11px]"
                      >
                        <div className="flex items-center gap-1.5 min-w-0">
                          <span
                            className={`rounded px-1.5 py-0.2 text-[10px] font-medium ${
                              rule.scope === "global"
                                ? "bg-sky-500/15 text-sky-300"
                                : "bg-violet-500/15 text-violet-300"
                            }`}
                          >
                            {t(rule.scope === "global" ? "rules.scope_global" : "rules.scope_session")}
                          </span>
                          <span className="font-mono text-slate-100 truncate">
                            {rule.tool_name}
                          </span>
                          {rule.session_id && (
                            <span className="text-[10px] text-slate-500 truncate">
                              ({rule.session_id})
                            </span>
                          )}
                        </div>
                        <button
                          type="button"
                          onClick={() => {
                            if (rule.scope === "global") {
                              void api.removeGlobalAllowTool(rule.tool_name);
                            } else if (rule.session_id) {
                              void api.revokeSessionRule(
                                rule.session_id,
                                rule.tool_name
                              );
                            }
                          }}
                          className="rounded p-1 text-slate-400 hover:bg-rose-500/15 hover:text-rose-300 cursor-pointer"
                          title={t("rules.revoke_tip")}
                        >
                          <Trash2 className="h-3 w-3" />
                        </button>
                      </div>
                    ))}
                  </div>
                ) : (
                  <div className="text-[11px] text-slate-500">
                    {t("rules.allowlist_empty")}
                  </div>
                )}
              </section>

              {/* Approval History */}
              <section className="rounded-xl border border-slate-800 bg-slate-900/75 p-3 space-y-2">
                <div className="flex items-center justify-between">
                  <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-100">
                    <History className="h-3.5 w-3.5 text-slate-400" />
                    {t("rules.history_title", { count: snapshot.history.length })}
                  </span>
                  {snapshot.history.length > 0 && (
                    <button
                      type="button"
                      onClick={() => void api.clearHistory()}
                      className="text-[10.5px] text-slate-400 hover:text-rose-300 cursor-pointer"
                    >
                      {t("rules.clear_history")}
                    </button>
                  )}
                </div>

                {snapshot.history.length > 0 ? (
                  <div className="space-y-1.5">
                    {snapshot.history.map((item) => {
                      const aMeta = getAgentMeta(item.agent);
                      return (
                        <div
                          key={item.id}
                          className="rounded-lg border border-slate-800/90 bg-slate-950/70 p-2 space-y-1"
                        >
                          <div className="flex items-center justify-between gap-2 text-[10.5px]">
                            <div className="flex items-center gap-1.5 min-w-0">
                              <span
                                className={`font-semibold ${aMeta.badgeText}`}
                              >
                                {aMeta.label}
                              </span>
                              <span className="font-mono text-slate-200 truncate">
                                {item.tool_name}
                              </span>
                              {item.risk_level === "high" && (
                                <span className="rounded bg-rose-500/20 px-1 text-[9.5px] text-rose-300">
                                  {t("rules.high_risk_tag")}
                                </span>
                              )}
                            </div>
                            <div className="flex items-center gap-1.5 shrink-0">
                              <span
                                className={`rounded border px-1.5 py-0.2 text-[9.5px] font-medium ${OUTCOME_CLS[item.outcome]}`}
                              >
                                {t(`outcome.${item.outcome}`)}
                              </span>
                              <span className="tabular-nums text-slate-500">
                                {formatTime(item.decided_at_ms)}
                              </span>
                            </div>
                          </div>
                          <div className="truncate font-mono text-[10.5px] text-slate-300">
                            {item.summary}
                          </div>
                          {item.reason && (
                            <div className="truncate text-[10px] text-slate-400">
                              {t("rules.reason_prefix")}
                              {item.reason}
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                ) : (
                  <div className="text-[11px] text-slate-500">
                    {t("rules.history_empty")}
                  </div>
                )}
              </section>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
