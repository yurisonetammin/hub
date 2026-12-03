import { useEffect, useState, type ReactNode } from "react";
import { BarChart3, RefreshCw, Settings } from "lucide-react";
import { useI18n } from "../../i18n";
import { formatReadAgo, getPanelPalette } from "./panelTheme";

/**
 * 3-part minimal HoverPanel footer matching Agent HUD 0.7.1:
 * - Left: Settings gear button (opens standalone Settings window) + optional compact extras
 * - Center: `上次读取 Xm 前` + spinning refresh button (`api.refreshAccountQuotas`)
 * - Right: Statistics bar-chart button (opens standalone Statistics window)
 */
export function PanelFooter({
  light,
  readAtMs,
  onOpenSettings,
  onOpenStats,
  onRefresh,
  leftExtras,
}: {
  light: boolean;
  readAtMs: number | null;
  onOpenSettings?: () => void;
  onOpenStats?: () => void;
  onRefresh?: () => Promise<unknown>;
  leftExtras?: ReactNode;
}) {
  const { t } = useI18n();
  const colors = getPanelPalette(light);
  const [refreshing, setRefreshing] = useState(false);
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 15_000);
    return () => window.clearInterval(id);
  }, []);

  useEffect(() => {
    setNow(Date.now());
  }, [readAtMs]);

  const handleRefresh = async () => {
    if (!onRefresh || refreshing) return;
    setRefreshing(true);
    try {
      await onRefresh();
    } finally {
      window.setTimeout(() => setRefreshing(false), 320);
    }
  };

  const agoText =
    readAtMs != null
      ? t("hover.last_read", { ago: formatReadAgo(readAtMs, now, t) })
      : null;

  return (
    <footer
      data-hud-footer
      className="flex shrink-0 items-center justify-between gap-2 px-1 pt-1"
      style={{ color: colors.secondary }}
    >
      {/* Left: Settings gear + compact extras */}
      <div className="flex items-center gap-0.5">
        <button
          type="button"
          onClick={onOpenSettings}
          disabled={!onOpenSettings}
          title={t("notch.open_settings")}
          aria-label={t("notch.open_settings")}
          className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md border-0 bg-transparent transition-colors hover:opacity-100 disabled:opacity-40"
          style={{ color: colors.secondary }}
        >
          <Settings className="h-[14px] w-[14px]" strokeWidth={1.7} />
        </button>
        {leftExtras}
      </div>

      {/* Center: Last read + Refresh spinner */}
      <div className="flex min-w-0 items-center gap-1 text-[11px]">
        {agoText && (
          <span
            className="hud-tabular truncate whitespace-nowrap"
            style={{ color: colors.secondary }}
          >
            {agoText}
          </span>
        )}
        {onRefresh && (
          <button
            type="button"
            onClick={() => void handleRefresh()}
            disabled={refreshing}
            title={t("quota.refresh")}
            aria-label={t("quota.refresh")}
            aria-busy={refreshing || undefined}
            className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-md border-0 bg-transparent transition-colors hover:opacity-100"
            style={{ color: colors.secondary }}
          >
            <RefreshCw
              className={`h-[12.5px] w-[12.5px] ${refreshing ? "animate-spin" : ""}`}
              strokeWidth={1.7}
            />
          </button>
        )}
      </div>

      {/* Right: Statistics bar-chart */}
      <div className="flex items-center gap-0.5">
        <button
          type="button"
          onClick={onOpenStats}
          disabled={!onOpenStats}
          title={t("notch.open_stats")}
          aria-label={t("notch.open_stats")}
          className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md border-0 bg-transparent transition-colors hover:opacity-100 disabled:opacity-40"
          style={{ color: colors.secondary }}
        >
          <BarChart3 className="h-[14px] w-[14px]" strokeWidth={1.7} />
        </button>
      </div>
    </footer>
  );
}
