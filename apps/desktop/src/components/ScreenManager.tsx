import { useState } from "react";
import { api } from "../api";
import { useI18n } from "../i18n";
import { nextDockSide } from "../screenLayout";
import type { HudSnapshotEx, MonitorInfoViewEx } from "../screenTypes";

interface Props {
  snapshot: HudSnapshotEx;
  monitors: MonitorInfoViewEx[];
  onRefresh: () => void;
}

/**
 * Per-display HUD management: pin the HUD to one screen by its persistent
 * device-path identity, show the rail on every screen, cycle a single
 * screen's dock side, and narrow a screen's rail to specific agents. Ids
 * survive display plug/unplug and reordering, so choices stick to the
 * physical monitor.
 */
export function ScreenManager({ snapshot, monitors, onRefresh }: Props) {
  const { t } = useI18n();
  const [busy, setBusy] = useState(false);

  const act = (fn: () => Promise<unknown>) => {
    if (busy) return;
    setBusy(true);
    void fn()
      .then(onRefresh)
      .catch(() => {})
      .finally(() => setBusy(false));
  };

  const allScreens = snapshot.config.hud_on_all_screens ?? false;
  const knownAgents = [...new Set(snapshot.sessions.map((s) => s.agent))];

  if (monitors.length === 0) {
    return null;
  }

  return (
    <div className="space-y-1.5">
      <div className="flex items-center justify-between">
        <span className="text-[11px] font-semibold text-slate-100">
          {t("screens.title")}
        </span>
        <label className="inline-flex cursor-pointer items-center gap-1.5 text-[10.5px] text-slate-300">
          <input
            type="checkbox"
            checked={allScreens}
            onChange={(e) => void act(() => api.setHudOnAllScreens(e.target.checked))}
            className="h-3 w-3 accent-sky-400"
          />
          {t("screens.all")}
        </label>
      </div>
      <div className="space-y-1">
        {monitors.map((m) => {
          const screen = snapshot.screens.find((s) => s.screen_id === m.screen_id);
          const target = screen?.is_target ?? snapshot.config.monitor_index === m.index;
          const enabled = screen?.enabled ?? target;
          const dockSide = screen?.dock_side ?? snapshot.config.dock_side;
          const filter = screen?.agent_filter ?? [];
          return (
            <div
              key={m.screen_id || m.index}
              className={`rounded-lg border px-2.5 py-1.5 text-[11px] ${
                target
                  ? "border-sky-400/50 bg-sky-500/15"
                  : "border-slate-800 bg-slate-950/70"
              }`}
            >
              <div className="flex items-center justify-between gap-2">
                <span className="truncate text-slate-200" title={m.screen_id}>
                  {t("rules.monitor_item", { num: m.index + 1, name: m.name })}
                  {m.is_primary ? t("rules.monitor_primary") : ""}
                  {target ? ` · ${t("screens.target")}` : ""}
                </span>
                <span className="shrink-0 tabular-nums text-[10.5px] text-slate-400">
                  {m.right - m.left}×{m.bottom - m.top} ·{" "}
                  {Math.round(m.dpi_scale * 100)}%
                </span>
              </div>
              <div className="mt-1 flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  disabled={busy || target}
                  onClick={() => void act(() => api.setTargetScreen(m.screen_id))}
                  className="rounded-md border border-slate-700 bg-slate-800 px-1.5 py-0.5 text-[10.5px] text-slate-200 hover:border-sky-500/60 hover:text-sky-200 disabled:cursor-default disabled:opacity-45 cursor-pointer"
                >
                  {t("screens.pin")}
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void act(() => api.setScreenEnabled(m.screen_id, !enabled))}
                  className={`rounded-md border px-1.5 py-0.5 text-[10.5px] cursor-pointer ${
                    enabled
                      ? "border-emerald-500/50 bg-emerald-500/10 text-emerald-200"
                      : "border-slate-700 bg-slate-800 text-slate-300 hover:text-slate-100"
                  }`}
                >
                  {enabled ? t("screens.enabled") : t("screens.disabled")}
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() =>
                    void act(() => api.setScreenDockSide(m.screen_id, nextDockSide(dockSide)))
                  }
                  className="rounded-md border border-slate-700 bg-slate-800 px-1.5 py-0.5 text-[10.5px] text-slate-300 hover:text-slate-100 cursor-pointer"
                  title={t("rail.switch_dock")}
                >
                  ⇄ {dockSide}
                </button>
              </div>
              {knownAgents.length > 0 && (
                <div className="mt-1.5 flex flex-wrap items-center gap-1 border-t border-slate-800/70 pt-1.5">
                  <span className="text-[10px] text-slate-400">{t("screens.filter")}</span>
                  <button
                    type="button"
                    disabled={busy || filter.length === 0}
                    onClick={() => void act(() => api.setScreenAgentFilter(m.screen_id, []))}
                    className={`rounded-full px-1.5 py-0.5 text-[10px] cursor-pointer border ${
                      filter.length === 0
                        ? "border-sky-400/50 bg-sky-500/15 text-sky-100"
                        : "border-slate-700 bg-slate-800 text-slate-300 hover:text-slate-100"
                    }`}
                  >
                    {t("screens.filter_all")}
                  </button>
                  {knownAgents.map((agent) => {
                    const on = filter.includes(agent);
                    return (
                      <button
                        key={agent}
                        type="button"
                        disabled={busy}
                        onClick={() =>
                          void act(() =>
                            api.setScreenAgentFilter(
                              m.screen_id,
                              on ? filter.filter((a) => a !== agent) : [...filter, agent]
                            )
                          )
                        }
                        className={`rounded-full px-1.5 py-0.5 text-[10px] cursor-pointer border ${
                          on
                            ? "border-emerald-400/50 bg-emerald-500/15 text-emerald-100"
                            : "border-slate-700 bg-slate-800 text-slate-400 hover:text-slate-100"
                        }`}
                      >
                        {agent}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
