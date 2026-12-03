import { AgentIcon } from "../AgentBadge";
import type { PanelSectionId } from "../../types";
import { chartSeriesColor, getPanelPalette } from "./panelTheme";

/**
 * Compact visual thumbnail preview of each HoverPanel section,
 * exported for Phase 3 Settings `PartSample` cards.
 */
export function PanelPartPreview({
  section,
  light = false,
}: {
  section: PanelSectionId | string;
  light?: boolean;
}) {
  const colors = getPanelPalette(light);

  if (section === "blocks") {
    return (
      <div
        className="flex flex-col gap-1.5 rounded-lg p-2"
        style={{
          background: colors.card,
          boxShadow: `inset 0 0 0 1px ${colors.divider}`,
        }}
      >
        <div className="flex items-center gap-1.5">
          <AgentIcon agent="codex" size={11} light={light} />
          <span className="text-[10px] font-semibold" style={{ color: colors.text }}>
            OpenAI
          </span>
          <span className="ml-auto text-[9px]" style={{ color: colors.tertiary }}>
            % · 5h
          </span>
        </div>
        {[
          { label: "5h", pct: 38, color: colors.ok },
          { label: "7d", pct: 74, color: colors.warning },
        ].map((row) => (
          <div key={row.label} className="flex items-center gap-1.5 text-[9px]">
            <span
              className="h-1.5 w-1.5 shrink-0 rounded-full"
              style={{ background: row.color }}
            />
            <span className="w-5 shrink-0" style={{ color: colors.secondary }}>
              {row.label}
            </span>
            <span
              className="h-1 flex-1 overflow-hidden rounded-full"
              style={{ background: colors.track }}
            >
              <span
                className="block h-full rounded-full"
                style={{ width: `${row.pct}%`, background: row.color }}
              />
            </span>
            <span className="hud-tabular w-6 text-right" style={{ color: row.color }}>
              {row.pct}%
            </span>
          </div>
        ))}
      </div>
    );
  }

  if (section === "tokens") {
    const bars = [24, 52, 36, 82, 65, 92, 48, 70, 42, 60];
    return (
      <div
        className="flex flex-col gap-1.5 rounded-lg p-2"
        style={{
          background: colors.card,
          boxShadow: `inset 0 0 0 1px ${colors.divider}`,
        }}
      >
        <div className="flex items-center justify-between text-[9.5px]">
          <span className="font-semibold" style={{ color: colors.text }}>
            Tokens
          </span>
          <span className="hud-tabular" style={{ color: colors.secondary }}>
            24h · 4.7M
          </span>
        </div>
        <div className="flex h-7 items-end gap-[2px]">
          {bars.map((h, i) => (
            <span
              key={i}
              className="flex-1 rounded-t-[1.5px]"
              style={{
                height: `${h}%`,
                background: chartSeriesColor(i % 2, light),
                opacity: 0.85,
              }}
            />
          ))}
        </div>
      </div>
    );
  }

  if (section === "sessions") {
    const rows = [
      { agent: "codex" as const, title: "Refactor HUD", age: "2m" },
      { agent: "claude_code" as const, title: "Fix build", age: "9m" },
    ];
    return (
      <div
        className="flex flex-col gap-1 rounded-lg p-2"
        style={{
          background: colors.card,
          boxShadow: `inset 0 0 0 1px ${colors.divider}`,
        }}
      >
        {rows.map((r) => (
          <div key={r.title} className="flex items-center gap-1.5 text-[9.5px]">
            <AgentIcon agent={r.agent} size={10} light={light} />
            <span className="min-w-0 flex-1 truncate" style={{ color: colors.text }}>
              {r.title}
            </span>
            <span className="hud-tabular" style={{ color: colors.tertiary }}>
              {r.age}
            </span>
          </div>
        ))}
      </div>
    );
  }

  if (section === "quotaHistory") {
    const bars = [30, 45, 78, 62, 40, 88, 55, 68];
    return (
      <div
        className="flex flex-col gap-1.5 rounded-lg p-2"
        style={{
          background: colors.card,
          boxShadow: `inset 0 0 0 1px ${colors.divider}`,
        }}
      >
        <div className="flex items-center gap-1.5 text-[9.5px]">
          <AgentIcon agent="claude_code" size={10} light={light} />
          <span className="font-semibold" style={{ color: colors.text }}>
            5h
          </span>
          <span className="hud-tabular ml-auto" style={{ color: colors.secondary }}>
            68%
          </span>
        </div>
        <div className="flex h-5 items-end gap-[2px]">
          {bars.map((h, i) => (
            <span
              key={i}
              className="flex-1 rounded-t-[1.5px]"
              style={{
                height: `${h}%`,
                background: h >= 85 ? colors.critical : h >= 70 ? colors.warning : colors.secondary,
                opacity: i === bars.length - 1 ? 0.95 : 0.55,
              }}
            />
          ))}
        </div>
      </div>
    );
  }

  // planValue
  return (
    <div
      className="flex flex-col gap-1 rounded-lg p-2"
      style={{
        background: colors.card,
        boxShadow: `inset 0 0 0 1px ${colors.divider}`,
      }}
    >
      <div className="flex items-center gap-1.5 text-[10px]">
        <AgentIcon agent="codex" size={10} light={light} />
        <span className="font-semibold" style={{ color: colors.text }}>
          Plus
        </span>
        <span className="hud-tabular ml-auto font-semibold" style={{ color: colors.okText }}>
          3.4×
        </span>
      </div>
      <span className="hud-tabular text-[9px]" style={{ color: colors.secondary }}>
        $20/mo · $68.00
      </span>
    </div>
  );
}
