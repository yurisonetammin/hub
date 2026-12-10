import { useState } from "react";
import { ChevronDown, Network, Plus } from "lucide-react";
import { api } from "../api";
import { useI18n } from "../i18n";
import { getAgentMeta } from "./AgentBadge";
import { formatQuantity } from "../quota";
import { RelayProfileFields } from "./RelayProfileFields";
import type { AccountQuotaView, RelayKind, RelaySettings, RelayView } from "../types";

const kinds: RelayKind[] = ["auto", "open_router", "new_api", "sub2_api", "custom"];
const defaults: RelaySettings = { enabled: false, kind: "auto", custom: null };
const customDefaults: NonNullable<RelaySettings["custom"]> = {
  endpoint: "",
  balance_pointer: "",
  divisor: 1,
  currency: "USD",
  key_header: null,
};
const inputClass = "w-full rounded border border-slate-700 bg-slate-900 px-2 py-1 text-slate-100";
const buttonClass = "rounded-md border border-slate-700 bg-slate-800 px-2 py-1 text-slate-200 hover:bg-slate-700 disabled:opacity-50";

export function RelaySettingsSection({ relays, settings, accounts, onToast }: {
  relays: RelayView[];
  settings: Record<string, RelaySettings>;
  accounts: AccountQuotaView[];
  onToast: (message: string) => void;
}) {
  const { t } = useI18n();
  const [adding, setAdding] = useState(false);
  const [saving, setSaving] = useState(false);
  const eligibleAccounts = accounts.filter((account) => !account.id.startsWith("relay:") && Boolean(account.account_label));
  const sorted = [...relays].sort((a, b) =>
    (settings[a.host]?.display_order ?? 65536) - (settings[b.host]?.display_order ?? 65536)
    || a.host.localeCompare(b.host)
  );
  const groups = new Map<string, {label: string; rows: RelayView[]}>();
  for (const relay of sorted) {
    const profile = settings[relay.host];
    const linked = profile?.linked_account_id;
    const group = profile?.display_group;
    const key = linked ? `account:${linked}` : group ? `group:${group}` : `host:${relay.host}`;
    const label = linked
      ? eligibleAccounts.find((account) => account.id === linked)?.account_label || t("quota.profile_missing_account")
      : group || "";
    const existing = groups.get(key);
    if (existing) existing.rows.push(relay);
    else groups.set(key, {label, rows: [relay]});
  }
  const add = async (host: string, key: string | null, settings: RelaySettings) => {
    setSaving(true);
    try {
      await api.saveManualRelay(host, settings, key);
      setAdding(false);
    } catch (error) {
      onToast(t("quota.toast_fail", { err: String(error) }));
    } finally {
      setSaving(false);
    }
  };
  return (
    <details className="rounded-xl border border-slate-800 bg-slate-900/75 p-3">
      <summary className="flex cursor-pointer list-none items-center gap-1.5 text-xs font-semibold text-slate-100 [&::-webkit-details-marker]:hidden">
        <Network className="h-3.5 w-3.5 text-sky-300" />
        {t("quota.relay_title")}
        <ChevronDown className="ml-auto h-3.5 w-3.5 text-slate-400" />
      </summary>
      <div className="mt-2 space-y-2">
        {adding ? (
          <div className="rounded-lg border border-slate-800 p-2 text-[10.5px]">
            <RelayEditor initial={{ ...defaults, enabled: true }} accounts={eligibleAccounts} saving={saving} onSave={add}
              onCancel={() => setAdding(false)} />
          </div>
        ) : (
          <button type="button" className={buttonClass + " inline-flex items-center gap-1 text-[10.5px]"}
            onClick={() => setAdding(true)}>
            <Plus className="h-3 w-3" />{t("quota.relay_add")}
          </button>
        )}
        {[...groups].map(([key, group]) => (
          <div key={key} className="space-y-2">
            {group.label && <h3 className="px-1 text-[11px] font-medium text-slate-300">{group.label}</h3>}
            {group.rows.map((relay) => (
              <RelaySettingsRow key={relay.host} relay={relay} current={settings[relay.host] ?? defaults}
                account={accounts.find((account) => account.id === "relay:" + relay.host)}
                accounts={eligibleAccounts} onToast={onToast} />
            ))}
          </div>
        ))}
      </div>
    </details>
  );
}

function RelaySettingsRow({ relay, current, account, accounts, onToast }: {
  relay: RelayView;
  current: RelaySettings;
  account?: AccountQuotaView;
  accounts: AccountQuotaView[];
  onToast: (message: string) => void;
}) {
  const { t } = useI18n();
  const [editing, setEditing] = useState(false);
  const [saving, setSaving] = useState(false);

  const save = async (settings: RelaySettings, key: string | null = null) => {
    setSaving(true);
    try {
      if (relay.manual) {
        await api.saveManualRelay(relay.host, settings, key);
      } else {
        await api.configureRelay(relay.host, settings);
        await api.refreshAccountQuotas();
      }
      setEditing(false);
    } catch (error) {
      onToast(t("quota.toast_fail", { err: String(error) }));
    } finally {
      setSaving(false);
    }
  };
  const remove = async () => {
    setSaving(true);
    try {
      await api.removeManualRelay(relay.host);
    } catch (error) {
      onToast(t("quota.toast_fail", { err: String(error) }));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="space-y-1.5 rounded-lg border border-slate-800 bg-slate-950/65 p-2 text-[10.5px]">
      <div className="flex justify-between gap-1">
        <div className="min-w-0">
          <div className="break-all font-semibold text-slate-100">{current.display_name || relay.host}</div>
          {current.display_name && <div className="break-all text-slate-400">{relay.host}</div>}
          <div className="text-slate-400">
            {[relay.manual ? t("quota.relay_manual") : "", ...relay.agents.map((agent) => getAgentMeta(agent).label)]
              .filter(Boolean).join(" · ")}
          </div>
        </div>
        <button
          type="button"
          aria-pressed={current.enabled}
          disabled={saving || (!relay.has_key && !current.enabled)}
          className={buttonClass + " shrink-0 self-start"}
          onClick={() => void save({ ...current, enabled: !current.enabled })}
        >
          {t(current.enabled ? "quota.relay_disable" : "quota.relay_enable")}
        </button>
      </div>
      {!relay.has_key && <p className="text-slate-400">{t("quota.relay_no_key")}</p>}
      {current.enabled && (
        <div className="flex flex-wrap items-center justify-between gap-1 text-slate-300">
          <span>{relay.detected_kind && t("quota.relay_" + relay.detected_kind)}</span>
          {account?.balance != null && (
            <strong className="tabular-nums text-emerald-300">
              {t("quota.relay_balance", {
                amount: formatQuantity(account.balance),
                currency: account.balance_currency ?? "",
              })}
            </strong>
          )}
        </div>
      )}
      {current.enabled && relay.group_ratio != null && (
        <div className="tabular-nums text-sky-300">
          {t("quota.relay_multiplier", { ratio: formatQuantity(relay.group_ratio), count: relay.priced_models })}
        </div>
      )}
      {current.enabled && account?.status === "auth_required" && (
        <p className="text-amber-300">{t("quota.relay_auth")}</p>
      )}
      {current.enabled && relay.has_key && account?.balance == null && account?.status !== "auth_required" && (
        <p className="text-slate-400">{t(relay.detected_kind ? "quota.relay_unread" : "quota.relay_choose")}</p>
      )}
      {!editing ? (
        <div className="flex gap-1">
          <button type="button" className={buttonClass} disabled={saving} onClick={() => setEditing(true)}>
            {t("quota.relay_configure")}
          </button>
          {relay.manual && <button type="button" className={buttonClass} disabled={saving}
            onClick={() => void remove()}>{t("quota.relay_remove")}</button>}
        </div>
      ) : (
        <RelayEditor host={relay.host} credentialEditable={relay.manual} initial={current} accounts={accounts} saving={saving}
          onSave={(_, key, settings) => save(settings, key)} onCancel={() => setEditing(false)} />
      )}
    </div>
  );
}

function RelayEditor({ host, credentialEditable, initial, accounts, saving, onSave, onCancel }: {
  host?: string;
  credentialEditable?: boolean;
  initial: RelaySettings;
  accounts: AccountQuotaView[];
  saving: boolean;
  onSave: (host: string, key: string | null, settings: RelaySettings) => Promise<void>;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const [origin, setOrigin] = useState(host ?? "");
  const [key, setKey] = useState("");
  const [selection, setSelection] = useState(initial);
  const [divisorText, setDivisorText] = useState(String(initial.custom?.divisor ?? 1));
  const custom = selection.custom ?? customDefaults;
  const changeCustom = (changes: Partial<NonNullable<RelaySettings["custom"]>>) => {
    setSelection({ ...selection, custom: { ...custom, ...changes } });
  };
  return (
    <form className="space-y-1.5" onSubmit={(event) => {
          event.preventDefault();
          if (saving) return;
          const settings = selection.kind === "custom"
            ? { ...selection, custom: { ...custom, divisor: Number(divisorText) } }
            : { ...selection, custom: null };
          void onSave(origin.trim(), key.trim() || null, {
            ...settings,
            display_name: settings.display_name?.trim() || null,
            display_group: settings.display_group?.trim() || null,
          });
        }}>
          {!host && (
            <label className="block text-slate-400">
              {t("quota.relay_origin")}
              <input required placeholder="relay.example.com" autoComplete="off" spellCheck={false}
                className={inputClass} value={origin} onChange={(event) => setOrigin(event.target.value)} />
            </label>
          )}
          {(!host || credentialEditable) && (
            <label className="block text-slate-400">
              {t("quota.relay_api_key")}
              <input required={!host} type="password" autoComplete="new-password" maxLength={2048}
                placeholder={host ? t("quota.relay_key_keep") : undefined}
                className={inputClass} value={key} onChange={(event) => setKey(event.target.value)} />
            </label>
          )}
          <RelayProfileFields settings={selection} accounts={accounts} inputClass={inputClass}
            onChange={(changes) => setSelection((previous) => ({...previous, ...changes}))} />
          <label className="block text-slate-400">
            {t("quota.relay_kind")}
            <select className={inputClass} value={selection.kind} onChange={(event) => {
              const kind = event.target.value as RelayKind;
              setSelection({ ...selection, kind, custom: kind === "custom" ? custom : null });
            }}>
              {kinds.map((kind) => <option key={kind} value={kind}>{t("quota.relay_" + kind)}</option>)}
            </select>
          </label>
          {selection.kind === "custom" && (
            <div className="grid gap-1.5 sm:grid-cols-2">
              <label className="text-slate-400">
                {t("quota.relay_endpoint")}
                <input required placeholder="/api/balance" className={inputClass} value={custom.endpoint}
                  onChange={(event) => changeCustom({ endpoint: event.target.value })} />
              </label>
              <label className="text-slate-400">
                {t("quota.relay_pointer")}
                <input required placeholder="/data/balance" className={inputClass} value={custom.balance_pointer}
                  onChange={(event) => changeCustom({ balance_pointer: event.target.value })} />
              </label>
              <label className="text-slate-400">
                {t("quota.relay_divisor")}
                <input required type="number" step="any" min="0.00000001" className={inputClass} value={divisorText}
                  onChange={(event) => setDivisorText(event.target.value)} />
              </label>
              <label className="text-slate-400">
                {t("quota.relay_currency")}
                <select className={inputClass} value={custom.currency}
                  onChange={(event) => changeCustom({ currency: event.target.value === "CNY" ? "CNY" : "USD" })}>
                  <option value="USD">USD</option>
                  <option value="CNY">CNY</option>
                </select>
              </label>
              <label className="text-slate-400">
                {t("quota.relay_header")}
                <input placeholder="Authorization" className={inputClass} value={custom.key_header ?? ""}
                  onChange={(event) => changeCustom({ key_header: event.target.value.trim() || null })} />
              </label>
            </div>
          )}
          <div className="flex gap-1">
            <button type="submit" className={buttonClass} disabled={saving}>{t("quota.relay_save")}</button>
            <button type="button" className={buttonClass} disabled={saving}
              onClick={onCancel}>{t("quota.relay_cancel")}</button>
          </div>
        </form>
  );
}

