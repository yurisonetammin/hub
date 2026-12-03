import { api } from "../../api";
import { AccountQuotaSection } from "../../components/AccountQuotaSection";
import { useI18n } from "../../i18n";
import type { HudSnapshotEx } from "../../screenTypes";
import type { QuotaDisplay } from "../../types";
import {
  SegmentedControl,
  SettingsRow,
  SettingsSection,
  SettingsStatusPill,
  pickText,
} from "./settingsShared";

interface Props {
  snapshot: HudSnapshotEx;
  onToast: (msg: string) => void;
}

export function SubscriptionsPane({ snapshot, onToast }: Props) {
  const { t, resolvedLang } = useI18n();
  const quotaDisplay: QuotaDisplay = snapshot.config.quota_display ?? "used";
  const officialAccounts = snapshot.accounts.filter(
    (a) => !a.id.startsWith("relay:"),
  );
  const readyCount = officialAccounts.filter((a) => a.status === "ok").length;

  const planValues = Object.values(snapshot.account_analytics?.accounts ?? {})
    .map((d) => d.plan_value)
    .filter((pv): pv is NonNullable<typeof pv> => pv != null);
  const totalMonthly = planValues.reduce((sum, p) => sum + p.monthly_usd, 0);
  const totalApiValue = planValues.reduce((sum, p) => sum + p.api_value_usd, 0);

  return (
    <div className="space-y-6">
      <SettingsSection title={t("stats.plans_title")}>
        <SettingsRow
          title={pickText(resolvedLang, {
            zh: "已连接的官方账户",
            en: "Connected official accounts",
            ja: "接続済み公式アカウント",
          })}
          subtitle={
            totalMonthly > 0
              ? pickText(resolvedLang, {
                  zh: `月费合计 $${totalMonthly.toFixed(0)} · 近 30 天折合 API 价值 $${totalApiValue.toFixed(2)}`,
                  en: `$${totalMonthly.toFixed(0)}/mo plans · $${totalApiValue.toFixed(2)} API value (30d)`,
                  ja: `月額合計 $${totalMonthly.toFixed(0)} · 30日 API 換算 $${totalApiValue.toFixed(2)}`,
                })
              : undefined
          }
        >
          <SettingsStatusPill tone={readyCount > 0 ? "green" : "neutral"}>
            {readyCount} / {officialAccounts.length}
          </SettingsStatusPill>
        </SettingsRow>

        <SettingsRow title={t("quota.display")}>
          <SegmentedControl<QuotaDisplay>
            ariaLabel={t("quota.display")}
            value={quotaDisplay}
            options={[
              ["used", t("quota.display_used")],
              ["remaining", t("quota.display_left")],
            ]}
            onChange={(mode) => void api.updateVisualConfig({ quota_display: mode })}
          />
        </SettingsRow>
      </SettingsSection>

      <SettingsSection title={t("quota.title")}>
        <div className="p-3.5">
          <AccountQuotaSection
            accounts={snapshot.accounts}
            analytics={snapshot.account_analytics}
            onToast={onToast}
          />
        </div>
      </SettingsSection>
    </div>
  );
}
