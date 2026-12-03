import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown, X } from "lucide-react";
import { AgentIcon, getAgentMeta } from "../AgentBadge";
import { useI18n } from "../../i18n";
import type { AgentKind, LedgerRange } from "../../types";
import { fmtLocalizedDate } from "./statsHelpers";

export interface FilterBarProps {
  agents: string[];
  selectedAgent: string | null;
  onSelectAgent: (agent: string | null) => void;
  excludeCacheRead: boolean;
  onChangeExcludeCacheRead: (exclude: boolean) => void;
  range: LedgerRange;
  onChangeRange: (range: LedgerRange) => void;
  selectedDay: string | null;
  onClearDay: () => void;
  light: boolean;
}

const RANGES: Array<{ value: LedgerRange; labelKey: string }> = [
  { value: "today", labelKey: "stats.range_today" },
  { value: "last7d", labelKey: "stats.range_7d" },
  { value: "last30d", labelKey: "stats.range_30d" },
  { value: "last90d", labelKey: "stats.range_90d" },
  { value: "last1y", labelKey: "stats.range_1y" },
];

export function FilterBar({
  agents,
  selectedAgent,
  onSelectAgent,
  excludeCacheRead,
  onChangeExcludeCacheRead,
  range,
  onChangeRange,
  selectedDay,
  onClearDay,
  light,
}: FilterBarProps) {
  const { t, resolvedLang } = useI18n();
  const [cacheMenuOpen, setCacheMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!cacheMenuOpen) return;
    const onPointerDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setCacheMenuOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setCacheMenuOpen(false);
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [cacheMenuOpen]);

  const chipStyle = (active: boolean) => ({
    background: active ? "var(--hud-segment-selected)" : "transparent",
    color: active ? "var(--hud-text)" : "var(--hud-text-secondary)",
    boxShadow: active
      ? light
        ? "0 0 0 1px rgba(0,0,0,0.10), 0 1px 2px rgba(0,0,0,0.06)"
        : "0 0 0 1px rgba(255,255,255,0.16)"
      : "inset 0 0 0 1px var(--hud-border)",
  });

  return (
    <div
      className="sticky top-0 z-20 flex flex-wrap items-center gap-3 border-b py-2.5"
      style={{
        backgroundColor: "var(--hud-bg)",
        borderColor: "var(--hud-border-subtle)",
      }}
    >
      {/* Left: Scrollable Agent Pills */}
      <div
        role="group"
        aria-label={t("stats.all_agents")}
        className="flex min-w-0 flex-1 items-center gap-1.5 overflow-x-auto hud-scroll py-0.5"
      >
        <button
          type="button"
          onClick={() => onSelectAgent(null)}
          className="inline-flex h-7 shrink-0 items-center gap-1.5 rounded-full px-3 text-[12px] transition cursor-pointer"
          style={{
            ...chipStyle(selectedAgent === null),
            fontWeight: selectedAgent === null ? 500 : 400,
          }}
        >
          {t("stats.all_agents")}
        </button>

        {agents.map((id) => {
          const active = selectedAgent === id;
          const meta = getAgentMeta(id);
          return (
            <button
              key={id}
              type="button"
              onClick={() => onSelectAgent(active ? null : id)}
              className="inline-flex h-7 shrink-0 items-center gap-1.5 rounded-full px-2.5 text-[12px] transition cursor-pointer"
              style={{
                ...chipStyle(active),
                fontWeight: active ? 500 : 400,
              }}
            >
              <AgentIcon agent={id as AgentKind} size={14} light={light} />
              <span>{meta.label}</span>
            </button>
          );
        })}
      </div>

      {/* Right: Cache-read dropdown, optional day chip, and 5-segment range */}
      <div className="ml-auto flex shrink-0 flex-wrap items-center gap-2">
        <div ref={menuRef} className="relative">
          <button
            type="button"
            onClick={() => setCacheMenuOpen((o) => !o)}
            className="inline-flex h-7 items-center gap-1.5 rounded-[7px] px-2.5 text-[12px] font-medium transition cursor-pointer"
            style={{
              background: "var(--hud-meter-track)",
              color: "var(--hud-text)",
            }}
          >
            <span>
              {excludeCacheRead
                ? t("stats.exclude_cache_read")
                : t("stats.include_cache_read")}
            </span>
            <ChevronDown className="h-3 w-3 opacity-70" />
          </button>

          {cacheMenuOpen && (
            <div
              className="absolute right-0 mt-1.5 w-44 rounded-lg border p-1 shadow-lg z-40"
              style={{
                backgroundColor: "var(--hud-popover)",
                borderColor: "var(--hud-border)",
              }}
            >
              {[
                { val: true, label: t("stats.exclude_cache_read") },
                { val: false, label: t("stats.include_cache_read") },
              ].map((opt) => {
                const checked = excludeCacheRead === opt.val;
                return (
                  <button
                    key={String(opt.val)}
                    type="button"
                    onClick={() => {
                      onChangeExcludeCacheRead(opt.val);
                      setCacheMenuOpen(false);
                    }}
                    className="flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-[12px] transition cursor-pointer hover:opacity-90"
                    style={{
                      background: checked ? "var(--hud-surface-muted)" : "transparent",
                      color: "var(--hud-text)",
                    }}
                  >
                    <span>{opt.label}</span>
                    {checked && <Check className="h-3.5 w-3.5 text-[#32d583]" />}
                  </button>
                );
              })}
            </div>
          )}
        </div>

        {selectedDay && (
          <button
            type="button"
            onClick={onClearDay}
            title={selectedDay}
            className="inline-flex h-7 items-center gap-1 rounded-full px-2.5 text-[12px] font-medium hud-tabular transition cursor-pointer"
            style={chipStyle(true)}
          >
            <span>{fmtLocalizedDate(selectedDay, resolvedLang, { withWeekday: true })}</span>
            <X className="h-3 w-3 opacity-70" />
          </button>
        )}

        <div className="hud-segmented" role="tablist" aria-label="Range">
          {RANGES.map((item) => {
            const active = !selectedDay && range === item.value;
            return (
              <button
                key={item.value}
                type="button"
                role="tab"
                aria-selected={active}
                data-active={active ? "true" : "false"}
                onClick={() => onChangeRange(item.value)}
                className="cursor-pointer"
              >
                {t(item.labelKey)}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
