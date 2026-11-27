import { useState } from "react";
import { ChevronDown, ChevronUp, Gauge, RefreshCw, Wallet } from "lucide-react";
import { api } from "../api";
import { useI18n } from "../i18n";
import type { AccountQuotaView, QuotaStatus, QuotaWindow } from "../types";
import { AgentIcon, getAgentMeta } from "./AgentBadge";

interface Props {
  accounts: AccountQuotaView[];
  onToast: (msg: string) => void;
}

const STATUS_PILL: Record<QuotaStatus, { cls: string; key: string }> = {
  ok: { cls: "border-emerald-400/35 bg-emerald-500/15 text-emerald-300", key: "quota.status_ok" },
  unavailable: { cls: "border-slate-600/40 bg-slate-800 text-slate-400", key: "quota.status_unavailable" },
  auth_required: { cls: "border-amber-400/35 bg-amber-500/15 text-amber-300", key: "quota.status_auth_required" },
  rate_limited: { cls: "border-rose-400/40 bg-rose-500/20 text-rose-200", key: "quota.status_rate_limited" },
  error: { cls: "border-rose-400/35 bg-rose-500/15 text-rose-300", key: "quota.status_error" },
};

function computeUsedPct(w: QuotaWindow): number | null {
  if (w.used_pct != null && Number.isFinite(w.used_pct)) {
    return Math.max(0, Math.min(100, w.used_pct));
  }
  if (w.remaining_pct != null && Number.isFinite(w.remaining_pct)) {
    return Math.max(0, Math.min(100, 100 - w.remaining_pct));
  }
  if (w.used != null && w.limit != null && w.limit > 0) {
    return Math.max(0, Math.min(100, (w.used / w.limit) * 100));
  }
  return null;
}

function fmtNum(v: number): string {
  if (Math.abs(v) >= 1000) return v.toLocaleString(undefined, { maximumFractionDigits: 1 });
  return Number.isInteger(v) ? String(v) : v.toFixed(2);
}

function fmtResetCountdown(resetsAtMs: number): string | null {
  const diffSec = Math.floor((resetsAtMs - Date.now()) / 1000);
  if (diffSec <= 0) return null;
  const days = Math.floor(diffSec / 86400);
  const hours = Math.floor((diffSec % 86400) / 3600);
  const mins = Math.floor((diffSec % 3600) / 60);
  if (days > 0) return `${days}d ${hours}h`;
  if (hours > 0) return `${hours}h ${mins}m`;
  return `${Math.max(1, mins)}m`;
}

function fmtBalance(balance: number, currency: string | null): string {
  const cur = (currency ?? "").trim();
  if (cur === "USD" || cur === "$") return `$${balance.toFixed(2)}`;
  if (cur === "CNY" || cur === "RMB" || cur === "¥") return `¥${balance.toFixed(2)}`;
  return cur ? `${fmtNum(balance)} ${cur}` : fmtNum(balance);
}

export function AccountQuotaSection({ accounts, onToast }: Props) {
  const { t } = useI18n();
  const [refreshing, setRefreshing] = useState(false);
  const [showInactive, setShowInactive] = useState(false);

  const handleRefresh = async () => {
    if (refreshing) return;
    setRefreshing(true);
    try {
      const snap = await api.refreshAccountQuotas();
      onToast(t("quota.toast_refreshed", { count: snap.accounts.length }));
    } catch (e) {
      onToast(t("quota.toast_fail", { err: String(e) }));
    } finally {
      setRefreshing(false);
    }
  };

  const activeAccounts = accounts.filter(
    (a) =>
      a.status === "ok" ||
      a.status === "rate_limited" ||
      a.windows.length > 0 ||
      a.balance != null
  );
  const inactiveAccounts = accounts.filter((a) => !activeAccounts.includes(a));
  const visibleAccounts =
    activeAccounts.length === 0 || showInactive
      ? accounts
      : activeAccounts;

  return (
    <section className="rounded-xl border border-slate-800 bg-slate-900/75 p-3 space-y-2.5">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 min-w-0">
          <Gauge className="h-3.5 w-3.5 text-sky-300 shrink-0" />
          <span className="text-xs font-semibold text-slate-100 truncate">
            {t("quota.title")}
          </span>
          {accounts.length > 0 && (
            <span className="rounded-full bg-slate-800 px-1.5 py-0.2 text-[10px] tabular-nums text-slate-300">
              {accounts.length}
            </span>
          )}
        </div>
        <button
          type="button"
          disabled={refreshing}
          onClick={() => void handleRefresh()}
          className="inline-flex shrink-0 items-center gap-1 rounded-md border border-slate-700 bg-slate-800 hover:bg-slate-700 disabled:opacity-60 px-2 py-0.5 text-[10.5px] text-slate-200 transition cursor-pointer"
        >
          <RefreshCw className={`h-3 w-3 ${refreshing ? "animate-spin text-sky-300" : ""}`} />
          {t(refreshing ? "quota.refreshing" : "quota.refresh")}
        </button>
      </div>

      {visibleAccounts.length === 0 ? (
        <div className="rounded-lg border border-dashed border-slate-800 bg-slate-950/50 px-3 py-4 text-center text-[11px] text-slate-400">
          {t("quota.empty")}
        </div>
      ) : (
        <div className="space-y-2">
          {visibleAccounts.map((acc) => {
            const meta = getAgentMeta(acc.agent);
            const st = STATUS_PILL[acc.status] ?? STATUS_PILL.unavailable;
            return (
              <div
                key={acc.id}
                className="rounded-lg border border-slate-800/90 bg-slate-950/65 p-2.5 space-y-2"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 min-w-0">
                    <span
                      className={`inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-md ring-1 ${meta.badgeBg} ${meta.badgeText} ${meta.ring}`}
                    >
                      <AgentIcon agent={acc.agent} size={12} />
                    </span>
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5 min-w-0">
                        <span className="truncate text-[11.5px] font-semibold text-slate-100">
                          {meta.label}
                        </span>
                        {acc.plan && (
                          <span className="shrink-0 rounded bg-sky-500/15 px-1 py-0.2 text-[9.5px] font-medium text-sky-300">
                            {acc.plan}
                          </span>
                        )}
                      </div>
                      {(acc.account_label || acc.provider !== meta.label) && (
                        <div className="truncate text-[10px] text-slate-400">
                          {acc.account_label ?? acc.provider}
                        </div>
                      )}
                    </div>
                  </div>

                  <span
                    className={`shrink-0 rounded border px-1.5 py-0.2 text-[9.5px] font-medium ${st.cls}`}
                  >
                    {t(st.key)}
                  </span>
                </div>

                {acc.balance != null && (
                  <div className="flex items-center justify-between rounded-md border border-slate-800 bg-slate-900/80 px-2 py-1 text-[10.5px]">
                    <span className="inline-flex items-center gap-1 text-slate-400">
                      <Wallet className="h-3 w-3 text-emerald-300" />
                      {acc.balance_currency?.toLowerCase().includes("credit")
                        ? t("quota.credits")
                        : t("quota.balance")}
                    </span>
                    <span className="tabular-nums font-semibold text-emerald-300">
                      {fmtBalance(acc.balance, acc.balance_currency)}
                    </span>
                  </div>
                )}

                {acc.windows.length > 0 && (
                  <div className="space-y-1.5">
                    {acc.windows.map((win, idx) => {
                      const usedPct = computeUsedPct(win);
                      const barCls =
                        usedPct == null
                          ? "bg-slate-600"
                          : usedPct >= 90
                          ? "bg-rose-500"
                          : usedPct >= 70
                          ? "bg-amber-400"
                          : "bg-emerald-400";
                      const resetTxt =
                        win.resets_at_ms != null ? fmtResetCountdown(win.resets_at_ms) : null;
                      const detailTxt =
                        win.used != null && win.limit != null
                          ? `${fmtNum(win.used)} / ${fmtNum(win.limit)}${win.unit ? ` ${win.unit}` : ""}`
                          : win.remaining_pct != null
                          ? t("quota.left_pct", { pct: Math.round(win.remaining_pct) })
                          : usedPct != null
                          ? t("quota.used_pct", { pct: Math.round(usedPct) })
                          : null;

                      return (
                        <div key={`${win.label}-${idx}`} className="space-y-0.5 text-[10.5px]">
                          <div className="flex items-center justify-between gap-2">
                            <span className="truncate text-slate-300">{win.label}</span>
                            <div className="flex items-center gap-1.5 shrink-0 tabular-nums">
                              {detailTxt && <span className="text-slate-200">{detailTxt}</span>}
                              {resetTxt && (
                                <span className="text-[9.5px] text-slate-400">
                                  {t("quota.resets_in", { time: resetTxt })}
                                </span>
                              )}
                            </div>
                          </div>
                          {usedPct != null && (
                            <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-800">
                              <div
                                className={`h-full rounded-full transition-all duration-300 ${barCls}`}
                                style={{ width: `${Math.max(2, usedPct)}%` }}
                              />
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                )}

                {acc.note && (
                  <div className="truncate text-[10px] text-slate-400" title={acc.note}>
                    {acc.note}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      {activeAccounts.length > 0 && inactiveAccounts.length > 0 && (
        <button
          type="button"
          onClick={() => setShowInactive((v) => !v)}
          className="w-full inline-flex items-center justify-center gap-1 rounded-lg border border-slate-800 bg-slate-950/60 hover:bg-slate-800/80 py-1 text-[10.5px] text-slate-400 hover:text-slate-200 transition cursor-pointer"
        >
          {showInactive ? (
            <>
              <ChevronUp className="h-3 w-3" />
              {t("quota.hide_inactive")}
            </>
          ) : (
            <>
              <ChevronDown className="h-3 w-3" />
              {t("quota.show_inactive", { count: inactiveAccounts.length })}
            </>
          )}
        </button>
      )}
    </section>
  );
}
