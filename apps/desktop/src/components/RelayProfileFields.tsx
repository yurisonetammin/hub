import { useI18n } from "../i18n";
import type { AccountQuotaView, RelaySettings } from "../types";

interface Props {
  settings: RelaySettings;
  accounts: AccountQuotaView[];
  inputClass: string;
  onChange: (value: Partial<RelaySettings>) => void;
}

export function RelayProfileFields({settings, accounts, inputClass, onChange}: Props) {
  const {t} = useI18n();
  const linked = settings.linked_account_id ?? "";
  const missing = linked && !accounts.some((account) => account.id === linked);
  return (
    <div className="grid gap-1.5 sm:grid-cols-2">
      <label className="text-slate-400">
        {t("quota.profile_name")}
        <input className={inputClass} maxLength={80} value={settings.display_name ?? ""}
          onChange={(event) => onChange({display_name: event.target.value})} />
      </label>
      <label className="text-slate-400">
        {t("quota.profile_order")}
        <input className={inputClass} type="number" min={0} max={65535} value={settings.display_order ?? ""}
          onChange={(event) => onChange({display_order: event.target.value === "" ? null : event.target.valueAsNumber})} />
      </label>
      <label className="text-slate-400">
        {t("quota.profile_group")}
        <input className={inputClass} maxLength={80} value={settings.display_group ?? ""} disabled={Boolean(linked)}
          onChange={(event) => onChange({display_group: event.target.value})} />
      </label>
      <label className="text-slate-400">
        {t("quota.profile_link")}
        <select className={inputClass} value={linked}
          onChange={(event) => onChange({linked_account_id: event.target.value || null})}>
          <option value="">{t("quota.profile_separate")}</option>
          {missing && <option value={linked}>{t("quota.profile_missing_account")}</option>}
          {accounts.map((account) => (
            <option key={account.id} value={account.id}>
              {account.provider} · {account.account_label || account.plan || account.id}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}
