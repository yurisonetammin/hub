import { AgentIcon, accountProviderLabel, getAgentMeta } from "../AgentBadge";
import { useI18n } from "../../i18n";
import type { AccountQuotaView, HudSnapshot, StatisticsResponse } from "../../types";
import { fmtMoney, pickLang, rangeSpanDays } from "./statsHelpers";

export interface PlanListCardProps {
  snapshot: HudSnapshot;
  data: StatisticsResponse | null;
  selectedAgent: string | null;
  light: boolean;
}

export function PlanListCard({
  snapshot,
  data,
  selectedAgent,
  light,
}: PlanListCardProps) {
  const { t, resolvedLang } = useI18n();
  const analyticsMap = snapshot.account_analytics?.accounts ?? {};

  const filteredAccounts = snapshot.accounts.filter(
    (acc) => !selectedAgent || acc.agent === selectedAgent,
  );

  // Subscription plan cards: non-relay accounts with a plan_value or plan label (and not pure balance-only)
  const planAccounts = filteredAccounts.filter((acc) => {
    if (acc.id.startsWith("relay:")) return false;
    const pv = analyticsMap[acc.id]?.plan_value;
    if (pv) return true;
    if (acc.plan && acc.plan.trim().length > 0) return true;
    return acc.windows.length > 0 && acc.balance == null;
  });

  // Prepaid API balance accounts (provider API balances or relays with balance)
  const balanceAccounts = filteredAccounts.filter((acc) => acc.balance != null);

  const days = data ? rangeSpanDays(data.from_ms, data.to_ms) : 30;
  const detailByAgent = new Map(
    (data?.agent_details ?? []).map((d) => [d.agent, d]),
  );
  const planCountByAgent = new Map<string, number>();
  for (const acc of planAccounts) {
    planCountByAgent.set(acc.agent, (planCountByAgent.get(acc.agent) ?? 0) + 1);
  }

  const subtitle = pickLang(
    resolvedLang,
    "每个订阅近 30 天按 API 目录价折合，对比同样天数的月费；每个 API 余额还剩多少",
    "Each plan's worth at API list prices vs its monthly fee; remaining balance on each prepaid API account",
    "各定額プランの直近30日API換算価値と月額費用の比較、および各APIプリペイド残高",
  );

  const renderPlanCard = (acc: AccountQuotaView) => {
    const meta = getAgentMeta(acc.agent);
    const pv = analyticsMap[acc.id]?.plan_value ?? null;
    const singleForAgent = (planCountByAgent.get(acc.agent) ?? 0) === 1;
    const rangeDetail = detailByAgent.get(acc.agent);

    let ratio: number | null = pv ? pv.value_multiple : null;
    let worthUsd: number | null = pv ? pv.api_value_usd : null;
    let partial = pv?.partial ?? false;

    if (pv && pv.monthly_usd > 0 && data && singleForAgent && rangeDetail) {
      const rangePrice = (pv.monthly_usd * days) / 30;
      worthUsd = rangeDetail.cost_usd;
      ratio = rangePrice > 0 ? worthUsd / rangePrice : null;
      partial = false;
    }

    const planName = pv?.tier || acc.plan || meta.label;
    const ratioLabel =
      ratio == null
        ? "—"
        : `${partial ? "≥" : ""}${ratio >= 10 ? Math.round(ratio) : ratio.toFixed(1)}×`;

    const feeText = pv && pv.monthly_usd > 0
      ? pickLang(
          resolvedLang,
          `${fmtMoney(pv.monthly_usd, "USD")}/月`,
          `${fmtMoney(pv.monthly_usd, "USD")}/mo`,
          `${fmtMoney(pv.monthly_usd, "USD")}/月`,
        )
      : pickLang(resolvedLang, "无月费标价", "No monthly list price", "月額定価なし");

    const worthText =
      worthUsd != null
        ? pickLang(
            resolvedLang,
            ` · 折合 ${fmtMoney(worthUsd, "USD")}`,
            ` · worth ${fmtMoney(worthUsd, "USD")}`,
            ` · 換算 ${fmtMoney(worthUsd, "USD")}`,
          )
        : "";

    return (
      <div
        key={acc.id}
        className="grid content-start gap-1 rounded-[10px] border px-3 py-2.5 min-w-0"
        style={{
          borderColor: "var(--hud-border-subtle)",
          background: "var(--hud-surface-muted)",
        }}
      >
        <div className="flex items-center justify-between gap-2 min-w-0">
          <div className="flex items-center gap-1.5 min-w-0">
            <AgentIcon agent={acc.agent} size={15} light={light} />
            <span className="shrink-0 text-[12.5px] font-semibold">{planName}</span>
            {acc.account_label && (
              <span
                className="truncate text-[11px]"
                style={{ color: "var(--hud-text-muted)" }}
                title={acc.account_label}
              >
                {acc.account_label}
              </span>
            )}
          </div>
          <span className="shrink-0 text-[16.5px] font-semibold hud-tabular">
            {ratioLabel}
          </span>
        </div>

        <div
          className="text-[11px] hud-tabular truncate"
          style={{ color: "var(--hud-text-muted)" }}
        >
          {feeText}
          {worthText}
        </div>

        {pv?.advice && (
          <div
            className="text-[10.5px] leading-snug"
            style={{ color: "var(--hud-text-secondary)" }}
          >
            {pv.advice.upgrade
              ? t("quota.upgrade", {
                  tier: pv.advice.tier,
                  price: fmtMoney(pv.advice.monthly_usd, "USD"),
                })
              : t("quota.downgrade", {
                  tier: pv.advice.tier,
                  price: fmtMoney(pv.advice.monthly_usd, "USD"),
                })}
          </div>
        )}
      </div>
    );
  };

  const renderBalanceCard = (acc: AccountQuotaView) => {
    const meta = getAgentMeta(acc.agent);
    const isCny = acc.balance_currency?.toUpperCase() === "CNY";
    const amountText = fmtMoney(acc.balance ?? 0, isCny ? "CNY" : "USD");
    const displayName = acc.id.startsWith("relay:")
      ? accountProviderLabel(acc.agent, acc.provider)
      : `${meta.label} API`;

    return (
      <div
        key={`bal-${acc.id}`}
        className="grid content-start gap-1 rounded-[10px] border px-3 py-2.5 min-w-0"
        style={{
          borderColor: "var(--hud-border-subtle)",
          background: "var(--hud-surface-muted)",
        }}
      >
        <div className="flex items-center justify-between gap-2 min-w-0">
          <div className="flex items-center gap-1.5 min-w-0">
            <AgentIcon agent={acc.agent} size={15} light={light} />
            <span className="truncate text-[12.5px] font-semibold">{displayName}</span>
            <span className="shrink-0 text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
              {t("quota.balance")}
            </span>
          </div>
          <span className="shrink-0 text-[16.5px] font-semibold hud-tabular">
            {amountText}
          </span>
        </div>
        <div
          className="truncate text-[11px]"
          style={{ color: "var(--hud-text-muted)" }}
        >
          {acc.note || t("stats.plans_prepaid_note")}
        </div>
      </div>
    );
  };

  return (
    <section className="hud-settings-card grid gap-3 px-4 py-3.5 min-w-0">
      <div>
        <h2 className="text-[13.5px] font-semibold leading-snug">
          {t("stats.plans_title")}
        </h2>
        <p className="mt-0.5 text-[11.5px]" style={{ color: "var(--hud-text-muted)" }}>
          {subtitle}
        </p>
      </div>

      {planAccounts.length === 0 && balanceAccounts.length === 0 ? (
        <div className="py-2 text-[12px]" style={{ color: "var(--hud-text-muted)" }}>
          {pickLang(
            resolvedLang,
            "暂未检测到已登录的订阅套餐或预付 API 余额",
            "No signed-in subscriptions or prepaid API balances detected",
            "契約プランまたは API プリペイド残高が検出されていません",
          )}
        </div>
      ) : (
        <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
          {planAccounts.map(renderPlanCard)}
          {balanceAccounts.map(renderBalanceCard)}
        </div>
      )}
    </section>
  );
}
