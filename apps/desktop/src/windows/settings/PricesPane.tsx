import { useEffect, useState } from "react";
import { api } from "../../api";
import { PricingSettings } from "../../components/ledger/PricingSettings";
import { useI18n } from "../../i18n";
import type { HudSnapshotEx } from "../../screenTypes";
import { SettingsRow, SettingsSection } from "./settingsShared";

interface Props {
  snapshot: HudSnapshotEx;
  onToast: (msg: string) => void;
}

export function PricesPane({ snapshot, onToast }: Props) {
  const { t } = useI18n();
  const [budget, setBudget] = useState(String(snapshot.config.daily_budget_usd));

  useEffect(() => {
    setBudget(String(snapshot.config.daily_budget_usd));
  }, [snapshot.config.daily_budget_usd]);

  const saveBudget = async () => {
    const parsed = Number.parseFloat(budget);
    if (Number.isFinite(parsed) && parsed > 0) {
      await api.updateHudSettings({ daily_budget_usd: parsed });
      onToast(t("ledger.toast_budget", { amount: parsed.toFixed(2) }));
    }
  };

  return (
    <div className="space-y-6">
      <SettingsSection
        title={t("settings.budget_title")}
        description={t("settings.budget_desc")}
      >
        <SettingsRow title={t("settings.budget_title")}>
          <div className="flex items-center gap-2">
            <span
              className="text-[12.5px] font-medium"
              style={{ color: "var(--hud-text-muted)" }}
            >
              $
            </span>
            <input
              type="number"
              step="0.5"
              min="0.5"
              value={budget}
              onChange={(e) => setBudget(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void saveBudget();
              }}
              className="hud-tabular w-24 rounded-md border px-2.5 py-1 text-[12px] outline-none"
              style={{
                backgroundColor: "var(--hud-surface-muted)",
                borderColor: "var(--hud-border)",
                color: "var(--hud-text)",
              }}
            />
            <button
              type="button"
              onClick={() => void saveBudget()}
              className="rounded-md px-3 py-1 text-[11.5px] font-medium text-white cursor-pointer"
              style={{ backgroundColor: "var(--hud-accent)" }}
            >
              {t("ledger.save")}
            </button>
          </div>
        </SettingsRow>
      </SettingsSection>

      <SettingsSection
        title={t("settings.pricing_card_title")}
        description={t("settings.pricing_card_desc")}
      >
        <div className="p-3.5">
          <PricingSettings onToast={onToast} />
        </div>
      </SettingsSection>
    </div>
  );
}
