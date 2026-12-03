import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Info, RotateCcw } from "lucide-react";
import { useI18n } from "../../i18n";
import type { ResetCredits } from "../../types";
import { getPanelPalette } from "./panelTheme";

function formatShortDay(ms: number, lang: string): string {
  return new Intl.DateTimeFormat(lang || undefined, {
    month: "short",
    day: "numeric",
  }).format(new Date(ms));
}

function formatFullExpiry(
  ms: number | null | undefined,
  lang: string,
  fallback: string,
): string {
  if (ms == null || !Number.isFinite(ms)) return fallback;
  return new Intl.DateTimeFormat(lang || undefined, {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).format(new Date(ms));
}

function resolveExpiryText(
  resets: ResetCredits,
  lang: string,
  t: (key: string, vars?: Record<string, string | number>) => string,
): { full: string; short: string } {
  const dated = resets.credits
    .map((c) => c.expires_at_ms)
    .filter((ms): ms is number => ms != null && Number.isFinite(ms))
    .sort((a, b) => a - b);
  const earliest =
    resets.earliest_expires_at_ms != null &&
    Number.isFinite(resets.earliest_expires_at_ms)
      ? resets.earliest_expires_at_ms
      : (dated[0] ?? null);

  if (earliest == null) {
    const label = t("hover.reset_credits_expiry_unavailable");
    return { full: label, short: label };
  }
  if (resets.credits.length > 0 && dated.length !== resets.available_count) {
    const day = formatShortDay(earliest, lang);
    return {
      full: t("hover.reset_credits_first_expires", { day }),
      short: t("hover.reset_credits_partial_expiry"),
    };
  }
  const day = formatShortDay(earliest, lang);
  return {
    full: t("hover.reset_credits_first_expires", { day }),
    short: day,
  };
}

/**
 * Displays earned usage reset credits (e.g. OpenAI/Codex `额度重置 · N 次可用 · 最早 ... 到期`)
 * with a floating portal detail card listing every credit's local expiry time on hover.
 */
export function ResetCreditsRow({
  resets,
  showExpiry = true,
  light,
}: {
  resets: ResetCredits;
  showExpiry?: boolean;
  light: boolean;
}) {
  const { t, resolvedLang } = useI18n();
  const colors = getPanelPalette(light);
  const rowRef = useRef<HTMLDivElement>(null);
  const [anchor, setAnchor] = useState<DOMRect | null>(null);

  const available = resets.available_count > 0;
  const expiry = resolveExpiryText(resets, resolvedLang, t);

  return (
    <div
      ref={rowRef}
      data-hud-reset-credits
      aria-label={t("hover.quota_reset")}
      onMouseEnter={() => {
        if (available) {
          setAnchor(rowRef.current?.getBoundingClientRect() ?? null);
        }
      }}
      onMouseLeave={() => setAnchor(null)}
      className="flex items-center gap-2 rounded-md px-1.5 py-0.5 text-[11.5px] leading-4 whitespace-nowrap transition-colors duration-120"
      style={{
        color: colors.secondary,
        background: anchor ? colors.selected : "transparent",
      }}
    >
      <RotateCcw
        size={11}
        strokeWidth={2.3}
        className="shrink-0"
        style={{ color: available ? colors.okText : colors.tertiary }}
      />
      <span className="shrink-0 font-medium" style={{ color: colors.secondary }}>
        {t("hover.quota_reset")}
      </span>
      <span
        className="hud-tabular shrink-0 font-semibold"
        style={{ color: available ? colors.okText : colors.secondary }}
      >
        {t("hover.reset_credits_available", { count: resets.available_count })}
      </span>
      {available && showExpiry ? (
        <span
          className="hud-tabular min-w-0 flex-1 truncate text-right text-[11px]"
          style={{ color: colors.secondary }}
          title={expiry.full}
        >
          {expiry.full}
        </span>
      ) : (
        <span className="min-w-0 flex-1" />
      )}
      {available && (
        <Info
          size={11}
          className="shrink-0"
          style={{ color: anchor ? colors.secondary : colors.tertiary }}
        />
      )}
      {anchor &&
        typeof document !== "undefined" &&
        createPortal(
          <ResetCreditsCard
            resets={resets}
            anchor={anchor}
            light={light}
            lang={resolvedLang}
          />,
          document.body,
        )}
    </div>
  );
}

function ResetCreditsCard({
  resets,
  anchor,
  light,
  lang,
}: {
  resets: ResetCredits;
  anchor: DOMRect;
  light: boolean;
  lang: string;
}) {
  const { t } = useI18n();
  const colors = getPanelPalette(light);
  const credits = resets.credits ?? [];
  const missing = Math.max(0, resets.available_count - credits.length);
  const width = 280;
  const left = Math.max(
    8,
    Math.min(anchor.right - width, window.innerWidth - width - 8),
  );
  const preferAbove = anchor.bottom + 140 > window.innerHeight;
  const top = preferAbove ? Math.max(8, anchor.top - 120) : anchor.bottom + 6;
  const unknown = t("hover.reset_credits_expiry_unavailable");

  return (
    <div
      role="tooltip"
      className="pointer-events-none fixed z-[1000] grid gap-2 rounded-[10px] p-3 text-[11px]"
      style={{
        left,
        top,
        width,
        color: colors.text,
        background: light ? "#f5f5f7" : "#1c1c1e",
        border: `1px solid ${colors.divider}`,
        boxShadow: "0 8px 24px rgba(0,0,0,0.35)",
      }}
    >
      <div className="flex items-center justify-between gap-2">
        <strong className="text-[12px] font-semibold">
          {t("hover.quota_reset")}
        </strong>
        <span
          className="hud-tabular font-semibold"
          style={{ color: colors.okText }}
        >
          {t("hover.reset_credits_available", { count: resets.available_count })}
        </span>
      </div>
      <span className="text-[10px]" style={{ color: colors.secondary }}>
        {t("hover.reset_credits_expires_local")}
      </span>
      {credits.length > 0 && (
        <div className="grid gap-1.5">
          {credits.map((credit, idx) => (
            <div key={credit.id || idx} className="flex items-center justify-between gap-2">
              <span style={{ color: colors.secondary }}>
                {t("hover.reset_credits_item", { number: idx + 1 })}
              </span>
              <span className="hud-tabular text-[11.5px]">
                {formatFullExpiry(credit.expires_at_ms, lang, unknown)}
              </span>
            </div>
          ))}
        </div>
      )}
      {missing > 0 && (
        <span style={{ color: colors.secondary }}>
          {t("hover.reset_credits_missing", { count: missing })}
        </span>
      )}
    </div>
  );
}
