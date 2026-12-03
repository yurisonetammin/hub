import { useCallback, useEffect, useRef, useState } from "react";
import {
  Download,
  FileJson,
  MoreHorizontal,
  RefreshCw,
  Settings,
} from "lucide-react";
import { api } from "../api";
import { resolveAppearance } from "../appearance";
import { downloadJsonFile, pickLang } from "../components/statistics/statsHelpers";
import { useI18n } from "../i18n";
import type { HudSnapshotEx } from "../screenTypes";
import type { LedgerRange, StatisticsResponse } from "../types";
import { OverviewTab } from "./statistics/OverviewTab";
import { SessionsTab } from "./statistics/SessionsTab";

export type StatisticsTabId = "usage" | "sessions";

export interface StatisticsWindowProps {
  snapshot: HudSnapshotEx;
  initialTab?: string | null;
  onOpenSettings?: () => void;
}

function normalizeTab(raw?: string | null): StatisticsTabId {
  return raw === "sessions" ? "sessions" : "usage";
}

export function StatisticsWindow({
  snapshot,
  initialTab,
  onOpenSettings,
}: StatisticsWindowProps) {
  const { t, resolvedLang } = useI18n();
  const [tab, setTab] = useState<StatisticsTabId>(() => normalizeTab(initialTab));
  const [refreshTick, setRefreshTick] = useState(0);
  const [menuOpen, setMenuOpen] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const latestExportRef = useRef<{
    data: StatisticsResponse | null;
    range: LedgerRange;
    day: string | null;
  }>({ data: null, range: "last30d", day: null });

  const light = resolveAppearance(snapshot.config.appearance) === "light";

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    window.setTimeout(() => {
      setToast((cur) => (cur === msg ? null : cur));
    }, 3200);
  }, []);

  useEffect(() => {
    let off: (() => void) | undefined;
    void api
      .subscribeStatisticsTab((next) => {
        setTab(normalizeTab(next));
      })
      .then((fn) => {
        off = fn;
      })
      .catch(() => {});
    return () => {
      if (off) off();
    };
  }, []);

  useEffect(() => {
    if (!menuOpen) return;
    const onDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenuOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [menuOpen]);

  const handleOpenSettings = () => {
    setMenuOpen(false);
    if (onOpenSettings) onOpenSettings();
    else void api.openSettingsWindow();
  };

  const handleExportCsv = async () => {
    setMenuOpen(false);
    try {
      const path = await api.exportLedgerCsv();
      showToast(t("ledger.toast_exported", { path }));
    } catch (e) {
      showToast(t("ledger.toast_export_fail", { err: String(e) }));
    }
  };

  const handleExportJson = () => {
    setMenuOpen(false);
    const { data, range, day } = latestExportRef.current;
    if (!data) {
      showToast(t("ledger.no_data"));
      return;
    }
    const suffix = day ?? range;
    downloadJsonFile(`agent-hud-statistics-${suffix}.json`, data);
    showToast(
      pickLang(
        resolvedLang,
        `已导出统计 JSON (${suffix})`,
        `Exported statistics JSON (${suffix})`,
        `統計 JSON をエクスポートしました (${suffix})`,
      ),
    );
  };

  const handleDataChange = useCallback(
    (payload: { data: StatisticsResponse | null; range: LedgerRange; day: string | null }) => {
      latestExportRef.current = payload;
    },
    [],
  );

  return (
    <div
      className="flex h-full w-full flex-col overflow-hidden select-text"
      style={{ backgroundColor: "var(--hud-bg)", color: "var(--hud-text)" }}
    >
      {/* Neutral 0.7.1 Top Bar */}
      <header
        className="grid h-12 shrink-0 grid-cols-3 items-center border-b px-5"
        style={{
          backgroundColor: "var(--hud-bg)",
          borderColor: "var(--hud-border-subtle)",
        }}
      >
        {/* Left spacer / toast */}
        <div className="flex items-center min-w-0">
          {toast && (
            <span
              className="max-w-full truncate rounded-full border px-2.5 py-0.5 text-[11px] font-medium"
              style={{
                background: "var(--hud-card)",
                borderColor: "var(--hud-border)",
                color: "var(--hud-text-secondary)",
              }}
            >
              {toast}
            </span>
          )}
        </div>

        {/* Centered 2-tab pill switcher: Usage | Sessions */}
        <div className="flex justify-center">
          <div className="hud-segmented" role="tablist" aria-label={t("stats.window_title")}>
            <button
              type="button"
              role="tab"
              aria-selected={tab === "usage"}
              data-active={tab === "usage" ? "true" : "false"}
              onClick={() => setTab("usage")}
              className="min-w-[64px] cursor-pointer"
            >
              {t("stats.tab_usage")}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={tab === "sessions"}
              data-active={tab === "sessions" ? "true" : "false"}
              onClick={() => setTab("sessions")}
              className="min-w-[64px] cursor-pointer"
            >
              {t("stats.tab_sessions_short")}
            </button>
          </div>
        </div>

        {/* Top-right subtle actions & overflow menu */}
        <div className="flex items-center justify-end gap-1.5">
          <button
            type="button"
            onClick={() => setRefreshTick((n) => n + 1)}
            title={pickLang(resolvedLang, "刷新数据", "Refresh", "更新")}
            className="inline-flex h-7 w-7 items-center justify-center rounded-md transition cursor-pointer hover:opacity-80"
            style={{
              background: "var(--hud-surface-muted)",
              color: "var(--hud-text-secondary)",
            }}
          >
            <RefreshCw className="h-3.5 w-3.5" />
          </button>

          <div ref={menuRef} className="relative">
            <button
              type="button"
              onClick={() => setMenuOpen((o) => !o)}
              aria-label="More actions"
              className="inline-flex h-7 w-7 items-center justify-center rounded-md transition cursor-pointer hover:opacity-80"
              style={{
                background: "var(--hud-surface-muted)",
                color: "var(--hud-text-secondary)",
              }}
            >
              <MoreHorizontal className="h-4 w-4" />
            </button>

            {menuOpen && (
              <div
                className="absolute right-0 mt-1.5 w-44 rounded-lg border p-1 shadow-xl z-40"
                style={{
                  backgroundColor: "var(--hud-popover)",
                  borderColor: "var(--hud-border)",
                  color: "var(--hud-text)",
                }}
              >
                <button
                  type="button"
                  onClick={() => void handleExportCsv()}
                  className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-[12px] cursor-pointer hover:opacity-80"
                >
                  <Download className="h-3.5 w-3.5 opacity-75" />
                  <span>{t("ledger.export_csv")}</span>
                </button>
                <button
                  type="button"
                  onClick={handleExportJson}
                  className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-[12px] cursor-pointer hover:opacity-80"
                >
                  <FileJson className="h-3.5 w-3.5 opacity-75" />
                  <span>{pickLang(resolvedLang, "导出 JSON", "Export JSON", "JSON エクスポート")}</span>
                </button>
                <div
                  className="my-1 border-t"
                  style={{ borderColor: "var(--hud-border-subtle)" }}
                />
                <button
                  type="button"
                  onClick={handleOpenSettings}
                  className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-[12px] cursor-pointer hover:opacity-80"
                >
                  <Settings className="h-3.5 w-3.5 opacity-75" />
                  <span>{t("stats.open_settings")}</span>
                </button>
              </div>
            )}
          </div>
        </div>
      </header>

      {/* Main Content */}
      <main className="flex-1 overflow-y-auto hud-scroll">
        <div className="mx-auto max-w-[1280px] px-5">
          {tab === "usage" ? (
            <OverviewTab
              snapshot={snapshot}
              light={light}
              refreshTick={refreshTick}
              onDataChange={handleDataChange}
            />
          ) : (
            <SessionsTab
              snapshot={snapshot}
              light={light}
              refreshTick={refreshTick}
              onToast={showToast}
            />
          )}
        </div>
      </main>
    </div>
  );
}

export default StatisticsWindow;
