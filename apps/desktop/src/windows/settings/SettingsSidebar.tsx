import { useEffect, useRef, useState } from "react";
import {
  Activity,
  BarChart3,
  MoreHorizontal,
  Move,
  RefreshCw,
} from "lucide-react";
import { useI18n } from "../../i18n";
import { pickText } from "./settingsShared";
import {
  SETTINGS_NAV_ITEMS,
  SIDEBAR_GROUPS,
  VALID_SECTIONS,
  normalizeSettingsSection,
  type SettingsNavItem,
  type SettingsSectionId,
  type SidebarGroupId,
} from "./settingsNav";

export {
  SETTINGS_NAV_ITEMS,
  SIDEBAR_GROUPS,
  VALID_SECTIONS,
  normalizeSettingsSection,
};
export type { SettingsNavItem, SettingsSectionId, SidebarGroupId };

interface Props {
  activeSection: SettingsSectionId;
  onSelect: (id: SettingsSectionId) => void;
  onOpenStatistics: () => void;
  onRefreshQuotas: () => void;
  onRepositionHud: () => void;
  appVersion: string;
}

export function SettingsSidebar({
  activeSection,
  onSelect,
  onOpenStatistics,
  onRefreshQuotas,
  onRepositionHud,
  appVersion,
}: Props) {
  const { t, resolvedLang } = useI18n();
  const [menuOpen, setMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!menuOpen) return;
    const onPointerDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenuOpen(false);
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [menuOpen]);

  return (
    <aside
      className="flex w-[208px] shrink-0 flex-col border-r select-none"
      style={{
        backgroundColor: "var(--hud-sidebar)",
        borderColor: "var(--hud-border-subtle)",
      }}
    >
      <nav
        aria-label={t("drawer.tab_rules")}
        className="flex-1 overflow-y-auto hud-scroll px-2.5 pt-3.5 pb-2 space-y-3.5"
      >
        {SIDEBAR_GROUPS.map((group) => {
          const items = SETTINGS_NAV_ITEMS.filter((item) => item.group === group.id);
          return (
            <div key={group.id} className="space-y-0.5">
              {items.map(({ id, labelKey, color, Icon }) => {
                const active = activeSection === id;
                return (
                  <button
                    key={id}
                    type="button"
                    aria-current={active ? "page" : undefined}
                    onClick={() => onSelect(id)}
                    className="flex w-full items-center gap-2.5 rounded-[7px] px-2 py-[6px] text-left text-[12.5px] font-medium transition cursor-pointer"
                    style={{
                      backgroundColor: active
                        ? "var(--hud-segment-selected)"
                        : "transparent",
                      color: active ? "var(--hud-text)" : "var(--hud-text-secondary)",
                    }}
                  >
                    <span
                      className="inline-flex h-[20px] w-[20px] shrink-0 items-center justify-center rounded-[5px] text-white shadow-xs"
                      style={{ backgroundColor: color }}
                    >
                      <Icon className="h-[12px] w-[12px]" strokeWidth={2.1} />
                    </span>
                    <span className="truncate">{t(labelKey)}</span>
                  </button>
                );
              })}
            </div>
          );
        })}
      </nav>

      {/* Bottom-left Agent HUD product footer + overflow menu */}
      <div
        ref={menuRef}
        className="relative border-t px-3 py-2.5"
        style={{ borderColor: "var(--hud-border-subtle)" }}
      >
        {menuOpen && (
          <div
            role="menu"
            className="absolute bottom-full left-2.5 right-2.5 mb-1.5 rounded-[10px] border p-1 shadow-xl z-30"
            style={{
              backgroundColor: "var(--hud-popover)",
              borderColor: "var(--hud-border)",
            }}
          >
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                setMenuOpen(false);
                onOpenStatistics();
              }}
              className="flex w-full items-center gap-2 rounded-[6px] px-2.5 py-1.5 text-left text-[12px] transition hover:bg-black/10 dark:hover:bg-white/10 cursor-pointer"
              style={{ color: "var(--hud-text)" }}
            >
              <BarChart3 className="h-3.5 w-3.5" style={{ color: "var(--hud-accent)" }} />
              <span>{t("settings.open_statistics")}</span>
            </button>
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                setMenuOpen(false);
                onRefreshQuotas();
              }}
              className="flex w-full items-center gap-2 rounded-[6px] px-2.5 py-1.5 text-left text-[12px] transition hover:bg-black/10 dark:hover:bg-white/10 cursor-pointer"
              style={{ color: "var(--hud-text)" }}
            >
              <RefreshCw className="h-3.5 w-3.5" style={{ color: "var(--hud-mint)" }} />
              <span>{t("quota.refresh")}</span>
            </button>
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                setMenuOpen(false);
                onRepositionHud();
              }}
              className="flex w-full items-center gap-2 rounded-[6px] px-2.5 py-1.5 text-left text-[12px] transition hover:bg-black/10 dark:hover:bg-white/10 cursor-pointer"
              style={{ color: "var(--hud-text)" }}
            >
              <Move className="h-3.5 w-3.5" style={{ color: "var(--hud-text-muted)" }} />
              <span>{t("tray.reposition")}</span>
            </button>
          </div>
        )}

        <div className="flex items-center gap-2.5">
          <div
            className="flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] text-white"
            style={{
              background: "linear-gradient(135deg, #0a84ff 0%, #5856d6 100%)",
            }}
          >
            <Activity className="h-3.5 w-3.5" />
          </div>
          <div className="min-w-0 flex-1 leading-tight">
            <div
              className="truncate text-[12px] font-semibold"
              style={{ color: "var(--hud-text)" }}
            >
              Agent HUD
            </div>
            <div
              className="hud-tabular truncate text-[10.5px]"
              style={{ color: "var(--hud-text-muted)" }}
            >
              {appVersion} · {t("settings.version_live")}
            </div>
          </div>
          <button
            type="button"
            aria-label={pickText(resolvedLang, {
              zh: "更多操作",
              en: "More actions",
              ja: "その他の操作",
            })}
            aria-expanded={menuOpen}
            onClick={() => setMenuOpen((v) => !v)}
            className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition hover:bg-black/10 dark:hover:bg-white/10 cursor-pointer"
            style={{ color: "var(--hud-text-muted)" }}
          >
            <MoreHorizontal className="h-4 w-4" />
          </button>
        </div>
      </div>
    </aside>
  );
}
