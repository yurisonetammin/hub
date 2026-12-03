import { useState } from "react";
import { useI18n } from "../../../i18n";
import type { TokenBreakdown } from "../../../types";
import { SESSION_COLORS, fmtCompactTok, fmtExactTok } from "./sessionHelpers";

interface Props {
  tokens: TokenBreakdown;
}

export function TokenBreakdownCard({ tokens }: Props) {
  const { t } = useI18n();
  const [hoveredKey, setHoveredKey] = useState<string | null>(null);

  const total = Math.max(
    1,
    tokens.input +
      tokens.reasoning +
      tokens.output +
      tokens.cache_read +
      tokens.cache_write,
  );

  const items = [
    { key: "input", label: t("stats.tok_input"), val: tokens.input, color: SESSION_COLORS.input },
    { key: "reasoning", label: t("stats.tok_reasoning"), val: tokens.reasoning, color: SESSION_COLORS.reasoning },
    { key: "output", label: t("stats.tok_output"), val: tokens.output, color: SESSION_COLORS.output },
    { key: "cache_read", label: t("sessions.tok_cache_read"), val: tokens.cache_read, color: SESSION_COLORS.cache_read },
    { key: "cache_write", label: t("stats.tok_cache_write"), val: tokens.cache_write, color: SESSION_COLORS.cache_write },
  ].filter((i) => i.val > 0 || i.key !== "cache_write");

  const hovered = items.find((i) => i.key === hoveredKey) ?? null;

  return (
    <div
      className="rounded-xl border p-3.5 space-y-2.5"
      style={{
        backgroundColor: "var(--hud-card)",
        borderColor: "var(--hud-card-border)",
      }}
    >
      <div className="flex items-baseline justify-between gap-2">
        <span className="text-[13px] font-semibold" style={{ color: "var(--hud-text)" }}>
          {t("sessions.token_types_title")}
        </span>
        <span className="hud-tabular text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
          {hovered
            ? `${hovered.label} ${fmtExactTok(hovered.val)}`
            : t("sessions.share_col")}
        </span>
      </div>

      {/* Multi-segment proportional bar */}
      <div
        className="flex h-2.5 w-full overflow-hidden rounded-full"
        style={{ backgroundColor: "var(--hud-meter-track)" }}
      >
        {items.map((item) => {
          const pct = (item.val / total) * 100;
          if (pct <= 0) return null;
          return (
            <div
              key={item.key}
              onMouseEnter={() => setHoveredKey(item.key)}
              onMouseLeave={() => setHoveredKey(null)}
              style={{
                width: `${Math.max(0.5, pct)}%`,
                backgroundColor: item.color,
                opacity: hoveredKey && hoveredKey !== item.key ? 0.55 : 1,
              }}
              title={`${item.label} ${fmtExactTok(item.val)}`}
            />
          );
        })}
      </div>

      <div className="space-y-1.5 pt-0.5">
        {items.map((item) => {
          const rawPct = (item.val / total) * 100;
          const pctLabel =
            item.val === 0
              ? "0%"
              : rawPct > 0 && rawPct < 1
                ? "<1%"
                : `${Math.round(rawPct)}%`;
          return (
            <div
              key={item.key}
              onMouseEnter={() => setHoveredKey(item.key)}
              onMouseLeave={() => setHoveredKey(null)}
              className="flex items-center justify-between gap-3 rounded-md px-1 py-0.5 text-[12px] transition"
              style={{
                backgroundColor:
                  hoveredKey === item.key ? "rgba(255,255,255,0.05)" : "transparent",
              }}
            >
              <span className="flex items-center gap-2" style={{ color: "var(--hud-text-secondary)" }}>
                <span
                  className="h-2 w-2 rounded-sm shrink-0"
                  style={{ backgroundColor: item.color }}
                />
                <span>{item.label}</span>
              </span>
              <span className="hud-tabular flex items-center gap-3">
                <span className="font-semibold" style={{ color: "var(--hud-text)" }}>
                  {fmtCompactTok(item.val)}
                </span>
                <span
                  className="w-8 text-right text-[11px]"
                  style={{ color: "var(--hud-text-muted)" }}
                >
                  {pctLabel}
                </span>
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
