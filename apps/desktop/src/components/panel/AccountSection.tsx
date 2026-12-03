import { api } from "../../api";
import { useI18n } from "../../i18n";
import type {
  AccountDetail,
  AccountQuotaView,
  QuotaDisplay,
  UsageBreakdownItem,
} from "../../types";
import { WEB_SIGN_IN_AGENTS } from "../agentMeta";
import { formatCompactTokens } from "../usage-meter";
import {
  formatMoney,
  formatReadAgo,
  getPanelPalette,
  middleTruncate,
  type DensitySpec,
  type PanelMeasure,
} from "./panelTheme";
import { ResetCreditsRow } from "./ResetCreditsRow";
import { SourceQuotaRow } from "./SourceQuotaRow";

export interface AccountSectionProps {
  account: AccountQuotaView;
  accountIndex: number;
  detail?: AccountDetail;
  agentUsage?: UsageBreakdownItem;
  isDeepSeek: boolean;
  measure: PanelMeasure;
  quotaDisplay: QuotaDisplay;
  shortestWindowFirst: boolean;
  warnPct: number;
  dangerPct: number;
  showReset: boolean;
  now: number;
  light: boolean;
  density: DensitySpec;
  onStats?: () => void;
}

/** One account block inside a provider card: header, quota rows, reset credits, or API balance. */
export function AccountSection({
  account: acc,
  accountIndex,
  detail,
  agentUsage,
  isDeepSeek,
  measure,
  quotaDisplay,
  shortestWindowFirst,
  warnPct,
  dangerPct,
  showReset,
  now,
  light,
  density,
  onStats,
}: AccountSectionProps) {
  const { t } = useI18n();
  const colors = getPanelPalette(light);

  const stale = Boolean(detail?.stale);
  const isCurrent = accountIndex === 0 && acc.status === "ok" && !stale;
  const accountTitle = acc.account_label?.trim() || null;

  const orderedWindows = isDeepSeek
    ? []
    : acc.windows
        .map((window, origIdx) => ({
          window,
          outlook: detail?.windows[origIdx],
        }))
        .sort((a, b) => {
          if (!shortestWindowFirst) return 0;
          const aSpan =
            a.window.resets_at_ms != null
              ? a.window.resets_at_ms - now
              : Number.MAX_SAFE_INTEGER;
          const bSpan =
            b.window.resets_at_ms != null
              ? b.window.resets_at_ms - now
              : Number.MAX_SAFE_INTEGER;
          return (
            (aSpan > 0 ? aSpan : Number.MAX_SAFE_INTEGER - 1) -
            (bSpan > 0 ? bSpan : Number.MAX_SAFE_INTEGER - 1)
          );
        });

  const resetCredits =
    !isDeepSeek &&
    acc.reset_credits &&
    (acc.reset_credits.available_count > 0 || acc.reset_credits.credits.length > 0)
      ? acc.reset_credits
      : null;

  return (
    <div
      className="flex flex-col"
      style={{
        gap: Math.max(2, density.block - 2),
        opacity: acc.status === "ok" && !stale ? 1 : 0.72,
      }}
    >
      {(accountTitle || acc.plan || isCurrent || stale) && (
        <div
          className="flex min-w-0 items-center gap-1.5 px-1.5 text-[11px] leading-[14px]"
          style={{ color: colors.secondary }}
        >
          {accountTitle && (
            <span
              className="min-w-0 truncate"
              style={{ color: colors.text, opacity: 0.85 }}
              title={accountTitle}
            >
              {middleTruncate(accountTitle, 26)}
            </span>
          )}
          {acc.plan && (
            <span
              className="shrink-0 rounded px-1 py-0.2 text-[10px] font-medium whitespace-nowrap"
              style={{
                background: colors.selected,
                color: colors.text,
              }}
            >
              {acc.plan}
            </span>
          )}
          <span className="flex-1" />
          <span
            className="hud-tabular shrink-0 whitespace-nowrap"
            style={{ color: colors.tertiary }}
          >
            {stale
              ? t("quota.stale")
              : isCurrent
                ? t("hover.current_account")
                : formatReadAgo(acc.updated_at_ms, now, t)}
          </span>
        </div>
      )}

      {/* Quota Window Rows (excluded for DeepSeek prepaid balance-only cards) */}
      {orderedWindows.length > 0 && (
        <div className="flex flex-col" style={{ gap: 1 }}>
          {orderedWindows.map(({ window: w, outlook }) => (
            <SourceQuotaRow
              key={w.label}
              window={w}
              outlook={outlook}
              measure={measure}
              quotaDisplay={quotaDisplay}
              warnPct={warnPct}
              dangerPct={dangerPct}
              stale={stale}
              now={now}
              light={light}
              showReset={showReset}
              rowPadding={density.row}
              onClick={onStats}
            />
          ))}
        </div>
      )}

      {/* Earned Reset Credits Row (e.g. OpenAI/Codex) */}
      {resetCredits && (
        <ResetCreditsRow
          resets={resetCredits}
          showExpiry={showReset}
          light={light}
        />
      )}

      {/* API Balance Row */}
      {acc.balance != null && (
        <button
          type="button"
          onClick={onStats}
          disabled={!onStats}
          className="flex w-full items-center justify-between gap-2 rounded-md border-0 bg-transparent px-1.5 py-1 text-left transition-colors"
          style={{
            cursor: onStats ? "pointer" : "default",
            color: colors.text,
          }}
        >
          <span className="text-[12px]" style={{ color: colors.secondary }}>
            {acc.balance_currency?.toLowerCase() === "credits"
              ? t("quota.credits")
              : t("quota.balance")}
          </span>
          <strong className="hud-tabular text-[13px] font-semibold">
            {formatMoney(acc.balance, acc.balance_currency)}
          </strong>
        </button>
      )}

      {/* Auth Required Notice */}
      {acc.status === "auth_required" && (
        <div className="flex items-center justify-between gap-2 px-1.5 text-[11px]">
          <span style={{ color: colors.secondary }}>
            {acc.note || t("quota.status_auth_required")}
          </span>
          {WEB_SIGN_IN_AGENTS.has(acc.agent) && (
            <button
              type="button"
              onClick={() => void api.openAccountSignIn(acc.agent)}
              className="shrink-0 cursor-pointer border-0 bg-transparent p-0 text-[11px] font-medium underline underline-offset-2"
              style={{ color: colors.accent }}
            >
              {t("quota.sign_in_open")}
            </button>
          )}
        </div>
      )}

      {orderedWindows.length === 0 &&
        acc.balance == null &&
        acc.status !== "auth_required" && (
          <div
            className="flex items-center justify-between gap-2 px-1.5 text-[11.5px]"
            style={{ color: colors.secondary }}
          >
            <span>{acc.note || t("ledger.total_30d")}</span>
            <strong className="hud-tabular" style={{ color: colors.text }}>
              {agentUsage && agentUsage.total_tokens > 0
                ? `${formatCompactTokens(agentUsage.total_tokens)} tok`
                : "--"}
            </strong>
          </div>
        )}
    </div>
  );
}
