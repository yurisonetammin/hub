import { useEffect, useState } from "react";
import { ChevronDown, ChevronUp, Gauge, RefreshCw, Wallet } from "lucide-react";
import { api } from "../api";
import { useI18n } from "../i18n";
import { formatQuantity } from "../quota";
import type { AccountAnalytics, AccountQuotaView, AgentKind, QuotaStatus } from "../types";
import { AgentIcon, accountProviderLabel, getAgentMeta } from "./AgentBadge";
import { QuotaIncident, QuotaPlanValue } from "./QuotaInsights";
import { QuotaWindowMeter } from "./QuotaWindowMeter";

const WEB_ACCOUNTS: AgentKind[] = ["workbuddy", "cursor", "trae", "trae_cn", "qoder", "qoder_cn"];

interface Props {
  accounts: AccountQuotaView[];
  analytics?: AccountAnalytics;
  onToast: (msg: string) => void;
  clientAgent?: AgentKind;
}

const STATUS_PILL: Record<QuotaStatus, { cls: string; key: string }> = {
  ok: { cls: "border-emerald-400/35 bg-emerald-500/15 text-emerald-300", key: "quota.status_ok" },
  unavailable: { cls: "border-slate-600/40 bg-slate-800 text-slate-400", key: "quota.status_unavailable" },
  auth_required: { cls: "border-amber-400/35 bg-amber-500/15 text-amber-300", key: "quota.status_auth_required" },
  rate_limited: { cls: "border-rose-400/40 bg-rose-500/20 text-rose-200", key: "quota.status_rate_limited" },
  error: { cls: "border-rose-400/35 bg-rose-500/15 text-rose-300", key: "quota.status_error" },
};

function fmtBalance(balance: number, currency: string | null): string {
  const cur = (currency ?? "").trim();
  if (cur === "USD" || cur === "$") return `$${balance.toFixed(2)}`;
  if (cur === "CNY" || cur === "RMB" || cur === "¥") return `¥${balance.toFixed(2)}`;
  return cur ? `${formatQuantity(balance)} ${cur}` : formatQuantity(balance);
}

export function AccountQuotaSection({ accounts, analytics, onToast, clientAgent }: Props) {
  const { t } = useI18n();
  const [refreshing, setRefreshing] = useState(false);
  const [showInactive, setShowInactive] = useState(false);
  const webAgents = clientAgent ? WEB_ACCOUNTS.filter((agent) => agent === clientAgent) : WEB_ACCOUNTS;
  const [signInAgent, setSignInAgent] = useState<AgentKind>(clientAgent ?? "cursor");
  const [showRemaining, setShowRemaining] = useState(() => localStorage.getItem("quota.showRemaining") === "1");
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 15_000);
    return () => window.clearInterval(timer);
  }, []);

  const handleRefresh = async () => {
    if (refreshing) return;
    setRefreshing(true);
    try {
      const snap = await api.refreshAccountQuotas();
      onToast(t("quota.toast_refreshed", { count: snap.accounts.filter((a) => !a.id.startsWith("relay:")).length }));
    } catch (e) {
      onToast(t("quota.toast_fail", { err: String(e) }));
    } finally {
      setRefreshing(false);
    }
  };
  const openSignIn = async (agent: AgentKind) => {
    try {
      await api.openAccountSignIn(agent);
      setSignInAgent(agent);
    } catch (error) {
      onToast(t("quota.sign_in_error", { err: String(error) }));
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
        <div role="group" aria-label={t("quota.display")} className="ml-auto inline-flex rounded-md border border-slate-700 text-[9.5px]">
          {[false, true].map((remaining) => (
            <button
              key={String(remaining)}
              type="button"
              aria-pressed={showRemaining === remaining}
              className={`px-1 py-0.5 ${showRemaining === remaining ? "bg-sky-500/20 text-sky-200" : "text-slate-400 hover:text-slate-200"}`}
              onClick={() => {
                setShowRemaining(remaining);
                localStorage.setItem("quota.showRemaining", remaining ? "1" : "0");
              }}
            >
              {t(remaining ? "quota.display_left" : "quota.display_used")}
            </button>
          ))}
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

      {Object.entries(analytics?.incidents ?? {}).filter(([agent]) => !clientAgent || agent === clientAgent).map(([agent, incident]) => (
        <QuotaIncident key={agent} vendor={getAgentMeta(agent as AgentKind).label} incident={incident} />
      ))}

      {webAgents.length > 0 && (!clientAgent || activeAccounts.length === 0) && <details className="rounded-lg border border-slate-800 px-2 py-1.5 text-[10.5px]">
        <summary className="cursor-pointer text-slate-300">{t("quota.sign_in_web")}</summary>
        <div className="mt-1.5 flex gap-1.5">
          <select aria-label={t("quota.sign_in_provider")} className="min-w-0 flex-1 rounded border border-slate-700 bg-slate-900 px-2 py-1 text-slate-100"
            value={signInAgent} onChange={(event) => setSignInAgent(event.target.value as AgentKind)}>
            {webAgents.map((agent) => <option key={agent} value={agent}>{getAgentMeta(agent).label}</option>)}
          </select>
          <button type="button" className="rounded border border-slate-700 bg-slate-800 px-2 py-1 text-slate-100"
            onClick={() => void openSignIn(signInAgent)}>{t("quota.sign_in_open")}</button>
        </div>
        <p className="mt-1.5 text-slate-400">
          {t(signInAgent === "cursor" ? "quota.sign_in_cursor_note" : "quota.sign_in_desktop_note")}
        </p>
      </details>}

      {visibleAccounts.length === 0 ? (
        <div className="rounded-lg border border-dashed border-slate-800 bg-slate-950/50 px-3 py-4 text-center text-[11px] text-slate-400">
          {t("quota.empty")}
        </div>
      ) : (
        <div className="space-y-2">
          {visibleAccounts.map((acc) => {
            const meta = getAgentMeta(acc.agent);
            const provider = accountProviderLabel(acc.agent, acc.provider);
            const detail = analytics?.accounts[acc.id];
            const st = STATUS_PILL[detail?.stale ? "unavailable" : acc.status] ?? STATUS_PILL.unavailable;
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
                      {(acc.account_label || provider !== meta.label) && (
                        <div className="truncate text-[10px] text-slate-400">
                          {acc.account_label ?? provider}
                        </div>
                      )}
                    </div>
                  </div>

                  <span
                    className={`shrink-0 rounded border px-1.5 py-0.2 text-[9.5px] font-medium ${st.cls}`}
                  >
                    {t(detail?.stale ? "quota.stale" : st.key)}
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
                    {acc.windows.map((win, idx) => (
                      <QuotaWindowMeter
                        key={`${win.label}-${idx}`}
                        window={win}
                        outlook={detail?.windows[idx]}
                        showRemaining={showRemaining}
                        now={now}
                      />
                    ))}
                  </div>
                )}

                {detail?.plan_value && <QuotaPlanValue plan={detail.plan_value} />}

                {acc.note && (
                  <div className="truncate text-[10px] text-slate-400" title={acc.note}>
                    {acc.note}
                  </div>
                )}
                {acc.status === "auth_required" && WEB_ACCOUNTS.includes(acc.agent) && (
                  <button type="button" className="rounded border border-slate-700 bg-slate-800 px-2 py-1 text-[10.5px] text-slate-100"
                    onClick={() => void openSignIn(acc.agent)}>{t("quota.sign_in_web")}</button>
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
