import { useEffect, useState } from "react";
import { ChevronDown, Plus } from "lucide-react";
import { api } from "../../api";
import { useI18n } from "../../i18n";
import type {
  CustomPrice,
  HudConfig,
  PriceCurrency,
  PriceListEntry,
  PriceListResponse,
  PriceRegion,
} from "../../types";
import { OriginBadge, fmtRate, fmtTokens, useResource } from "./common";
import { PriceEditor } from "./PriceEditor";
import { RelayMultipliers } from "./RelayMultipliers";

type PricingPatch = Parameters<typeof api.setLedgerPricing>[0];

export function PricingSettings({ onToast }: { onToast: (msg: string) => void }) {
  const { t } = useI18n();
  const [config, setConfig] = useState<HudConfig | null>(null);
  const [editing, setEditing] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [newModel, setNewModel] = useState("");
  const [fx, setFx] = useState("");
  const [retention, setRetention] = useState("");
  const { data, loading, refresh } = useResource<PriceListResponse>(
    () => api.ledgerPriceList(),
    [],
  );

  useEffect(() => {
    let alive = true;
    api
      .getSnapshot()
      .then((snap) => {
        if (!alive) return;
        setConfig(snap.config);
        if (snap.config.fx_cny_per_usd != null) setFx(String(snap.config.fx_cny_per_usd));
        if (snap.config.ledger_retention_days != null) {
          setRetention(String(snap.config.ledger_retention_days));
        }
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  const save = async (patch: PricingPatch) => {
    try {
      const snap = await api.setLedgerPricing(patch);
      setConfig(snap.config);
      refresh();
      onToast(t("ledger.saved"));
    } catch (e) {
      onToast(t("ledger.toast_pricing_fail", { err: String(e) }));
    }
  };

  const region: PriceRegion = config?.price_region ?? data?.region ?? "international";
  const customMap: Record<string, CustomPrice> = config?.custom_prices ?? {};
  const entries = data?.entries ?? [];
  // Custom-priced models with no usage in the last 30 days never appear in the
  // backend list — merge them in so they stay visible, editable and deletable.
  const listed = new Set(entries.map((e) => e.model.toLowerCase()));
  const fallbackCurrency: PriceCurrency = region === "china" ? "cny" : "usd";
  const customOnly: PriceListEntry[] = Object.entries(customMap)
    .filter(([model]) => !listed.has(model.toLowerCase()))
    .map(([model, c]) => ({
      model,
      currency: c.currency ?? fallbackCurrency,
      input: c.input ?? 0,
      output: c.output ?? 0,
      cache_read: c.cache_read ?? 0,
      cache_write: c.cache_write ?? 0,
      origin: "custom" as const,
      is_custom: true,
      tokens_30d: 0,
      cost_30d_usd: 0,
    }));
  const rows = [...entries, ...customOnly].sort(
    (a, b) => b.cost_30d_usd - a.cost_30d_usd || a.model.localeCompare(b.model),
  );
  const customOnlySet = new Set(customOnly.map((e) => e.model));
  const relayHosts = [
    ...(data?.relays ?? []).map((r) => r.host),
    ...Object.keys(config?.relay_multipliers ?? {}).filter(
      (k) => !(data?.relays ?? []).some((r) => r.host === k),
    ),
  ];

  const saveFx = () => {
    const n = Number.parseFloat(fx);
    if (Number.isFinite(n) && n > 0 && n !== (config?.fx_cny_per_usd ?? 0)) {
      void save({ fx_cny_per_usd: n });
    }
  };
  const saveRetention = () => {
    const n = Number.parseInt(retention, 10);
    if (Number.isFinite(n) && n !== (config?.ledger_retention_days ?? 0)) {
      void save({ ledger_retention_days: Math.min(3650, Math.max(7, n)) });
    }
  };

  return (
    <details className="rounded-xl border border-slate-800 bg-slate-900/75 p-3">
      <summary className="flex cursor-pointer list-none items-center gap-1.5 text-[11px] font-semibold text-slate-100 [&::-webkit-details-marker]:hidden">
        <span className="text-sky-300">¥$</span>
        {t("ledger.pricing")}
        <ChevronDown className="ml-auto h-3.5 w-3.5 text-slate-400" />
      </summary>

      <div className="mt-2 space-y-2.5">
        <div className="flex items-center justify-between gap-2 text-[10.5px]">
          <span className="text-slate-400">{t("ledger.price_region")}</span>
          <div className="flex items-center gap-1">
            {(["international", "china"] as PriceRegion[]).map((r) => (
              <button
                key={r}
                type="button"
                onClick={() => void save({ price_region: r })}
                className={`cursor-pointer rounded-md px-2 py-0.5 text-[10px] ${
                  region === r
                    ? "bg-sky-500/20 text-sky-200 ring-1 ring-sky-400/35"
                    : "bg-slate-800 text-slate-400 hover:text-slate-200"
                }`}
              >
                {t(r === "international" ? "ledger.region_international" : "ledger.region_china")}
              </button>
            ))}
          </div>
        </div>

        <div className="grid grid-cols-2 gap-1.5 text-[10px]">
          <label className="space-y-0.5">
            <span className="block text-[9px] text-slate-500">{t("ledger.fx")}</span>
            <input
              type="number"
              step="0.01"
              min="0.01"
              value={fx}
              onChange={(e) => setFx(e.target.value)}
              onBlur={saveFx}
              onKeyDown={(e) => {
                if (e.key === "Enter") saveFx();
              }}
              className="w-full rounded border border-slate-700 bg-slate-950 px-1.5 py-0.5 text-[10px] tabular-nums text-slate-100"
            />
          </label>
          <label className="space-y-0.5">
            <span className="block text-[9px] text-slate-500">{t("ledger.retention")}</span>
            <input
              type="number"
              step="1"
              min="7"
              max="3650"
              value={retention}
              onChange={(e) => setRetention(e.target.value)}
              onBlur={saveRetention}
              onKeyDown={(e) => {
                if (e.key === "Enter") saveRetention();
              }}
              className="w-full rounded border border-slate-700 bg-slate-950 px-1.5 py-0.5 text-[10px] tabular-nums text-slate-100"
            />
          </label>
        </div>

        <div className="space-y-1">
          <div className="flex items-center justify-between">
            <span className="text-[10px] font-medium text-slate-400">{t("ledger.price_list")}</span>
            {loading && <span className="text-[9px] text-slate-500">{t("ledger.loading")}</span>}
          </div>
          {entries.length === 0 && customOnly.length > 0 && (
            <div className="text-[9px] text-slate-500">{t("ledger.price_list_custom_only")}</div>
          )}
          {rows.map((e) => {
            const sym = e.currency === "cny" ? "¥" : "$";
            const isCustomOnly = customOnlySet.has(e.model);
            const rate = (v: number) =>
              isCustomOnly && !(v > 0) ? t("ledger.rate_unset") : fmtRate(v);
            return (
              <div
                key={e.model}
                className="space-y-0.5 rounded-lg border border-slate-800/80 bg-slate-950/50 px-1.5 py-1"
              >
                <div className="flex items-center justify-between gap-2 text-[10.5px]">
                  <span className="flex min-w-0 items-center gap-1">
                    <span className="truncate font-medium text-slate-200">{e.model}</span>
                    <OriginBadge origin={e.origin} />
                  </span>
                  <span className="flex shrink-0 items-center gap-1.5 text-[9.5px] tabular-nums text-slate-400">
                    <span className="text-sky-300">{fmtTokens(e.tokens_30d)}</span>
                    <span className="text-emerald-300">${e.cost_30d_usd.toFixed(2)}</span>
                    <button
                      type="button"
                      onClick={() => setEditing(editing === e.model ? null : e.model)}
                      className="cursor-pointer text-slate-400 hover:text-sky-300"
                    >
                      {t("ledger.edit")}
                    </button>
                  </span>
                </div>
                {editing === e.model ? (
                  <PriceEditor
                    model={e.model}
                    entry={e}
                    custom={customMap[e.model]}
                    onSave={(m, price) => {
                      void save({ custom_prices: { ...customMap, [m]: price } });
                      setEditing(null);
                    }}
                    onDelete={(m) => {
                      const next = { ...customMap };
                      delete next[m];
                      void save({ custom_prices: next });
                      setEditing(null);
                    }}
                    onCancel={() => setEditing(null)}
                  />
                ) : (
                  <div className="truncate text-[9px] tabular-nums text-slate-500">
                    {t("ledger.tok_input")} {sym}
                    {rate(e.input)} · {t("ledger.tok_output")} {sym}
                    {rate(e.output)} · {t("ledger.tok_cache_read")} {sym}
                    {rate(e.cache_read)} · {t("ledger.tok_cache_write")} {sym}
                    {rate(e.cache_write)}
                  </div>
                )}
              </div>
            );
          })}

          {adding ? (
            <div className="flex items-center gap-1 text-[10px]">
              <input
                value={newModel}
                placeholder={t("ledger.model")}
                onChange={(e) => setNewModel(e.target.value)}
                className="min-w-0 flex-1 rounded border border-slate-700 bg-slate-950 px-1.5 py-0.5 text-[10px] text-slate-100"
              />
              <button
                type="button"
                disabled={!newModel.trim()}
                onClick={() => {
                  const model = newModel.trim();
                  void save({
                    custom_prices: {
                      ...customMap,
                      [model]: {
                        currency: region === "china" ? "cny" : "usd",
                        input: 0,
                        output: 0,
                        cache_read: 0,
                        cache_write: 0,
                      },
                    },
                  });
                  setAdding(false);
                  setNewModel("");
                  setEditing(model);
                }}
                className="cursor-pointer rounded bg-sky-500 px-1.5 py-0.5 font-semibold text-slate-950 disabled:opacity-50"
              >
                {t("ledger.save")}
              </button>
              <button
                type="button"
                onClick={() => setAdding(false)}
                className="cursor-pointer rounded bg-slate-800 px-1.5 py-0.5 text-slate-300"
              >
                {t("ledger.cancel")}
              </button>
            </div>
          ) : (
            <button
              type="button"
              onClick={() => setAdding(true)}
              className="inline-flex cursor-pointer items-center gap-1 rounded-md border border-slate-700 bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-200 hover:bg-slate-700"
            >
              <Plus className="h-3 w-3" />
              {t("ledger.add_price")}
            </button>
          )}
        </div>

        <div className="space-y-1">
          <div className="text-[10px] font-medium text-slate-400">{t("ledger.relay_mult")}</div>
          <RelayMultipliers
            hosts={relayHosts}
            multipliers={config?.relay_multipliers ?? {}}
            onSave={(next) => void save({ relay_multipliers: next })}
          />
        </div>
      </div>
    </details>
  );
}
