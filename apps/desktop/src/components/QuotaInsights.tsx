import { CircleAlert } from "lucide-react";
import { useI18n } from "../i18n";
import type { PlanValue, ServiceIncident } from "../types";

export function QuotaPlanValue({ plan }: { plan: PlanValue }) {
  const { t } = useI18n();
  const minimum = plan.partial ? "≥ " : "";
  return (
    <div className="rounded-md border border-sky-400/20 bg-sky-400/5 px-2 py-1.5 text-[10.5px] text-slate-300">
      <div className="font-semibold text-sky-200">{t("quota.plan_value", { tier: plan.tier })}</div>
      <div className="tabular-nums" title={t("quota.plan_value_help")}>
        {t("quota.roi_detail", {
          value: minimum + "$" + plan.api_value_usd.toFixed(2),
          price: "$" + plan.monthly_usd.toFixed(2),
          multiple: minimum + plan.value_multiple.toFixed(2),
        })}
      </div>
      {plan.advice && (
        <div className="pt-0.5 text-emerald-300">
          {t(plan.advice.upgrade ? "quota.upgrade" : "quota.downgrade", {
            tier: plan.advice.tier,
            price: "$" + plan.advice.monthly_usd.toFixed(2),
          })}
        </div>
      )}
    </div>
  );
}

export function QuotaIncident({ vendor, incident }: { vendor: string; incident: ServiceIncident }) {
  const { t } = useI18n();
  return (
    <div className="flex gap-1.5 rounded-md border border-amber-500/25 bg-amber-500/10 px-2 py-1.5 text-[10.5px] text-amber-200">
      <CircleAlert className="h-3.5 w-3.5 shrink-0" />
      <div className="min-w-0 space-y-0.5">
        <div className="font-semibold">{vendor} · {t(`quota.service_${incident.status}`)}</div>
        <div className="break-words">{incident.incident ?? incident.components.join(" · ")}</div>
        <a className="underline" href={incident.page} target="_blank" rel="noreferrer">
          {t("quota.service_page")}
        </a>
      </div>
    </div>
  );
}

