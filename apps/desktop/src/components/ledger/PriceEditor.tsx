import { useState } from "react";
import { useI18n } from "../../i18n";
import type { CustomPrice, PriceCurrency, PriceListEntry } from "../../types";

const FIELDS = ["input", "output", "cache_read", "cache_write"] as const;
type Field = (typeof FIELDS)[number];

/** Inline editor for one model's custom price: 4 rates (per 1M tokens) + currency. */
export function PriceEditor({
  model,
  entry,
  custom,
  onSave,
  onDelete,
  onCancel,
}: {
  model: string;
  entry?: PriceListEntry;
  custom?: CustomPrice;
  onSave: (model: string, price: CustomPrice) => void;
  onDelete: (model: string) => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const init = (f: Field): string =>
    String(custom?.[f] ?? entry?.[f] ?? 0);
  const [rates, setRates] = useState<Record<Field, string>>({
    input: init("input"),
    output: init("output"),
    cache_read: init("cache_read"),
    cache_write: init("cache_write"),
  });
  const [currency, setCurrency] = useState<PriceCurrency>(
    custom?.currency ?? entry?.currency ?? "usd",
  );

  const build = (): CustomPrice => ({
    currency,
    input: num(rates.input),
    output: num(rates.output),
    cache_read: num(rates.cache_read),
    cache_write: num(rates.cache_write),
  });

  return (
    <div className="space-y-1.5 rounded-md border border-slate-700/70 bg-slate-950/80 p-1.5">
      <div className="grid grid-cols-4 gap-1">
        {FIELDS.map((f) => (
          <label key={f} className="space-y-0.5">
            <span className="block truncate text-[8.5px] text-slate-500">{t(`ledger.tok_${f}`)}</span>
            <input
              type="number"
              step="0.01"
              min="0"
              value={rates[f]}
              onChange={(e) => setRates({ ...rates, [f]: e.target.value })}
              className="w-full rounded border border-slate-700 bg-slate-950 px-1 py-0.5 text-[10px] tabular-nums text-slate-100"
            />
          </label>
        ))}
      </div>
      <div className="flex items-center justify-between gap-1.5">
        <span className="flex items-center gap-1 text-[9px] text-slate-500">
          {t("ledger.per_1m")}
          <select
            value={currency}
            onChange={(e) => setCurrency(e.target.value as PriceCurrency)}
            className="rounded border border-slate-700 bg-slate-950 px-1 py-0.5 text-[10px] text-slate-100"
          >
            <option value="usd">USD</option>
            <option value="cny">CNY</option>
          </select>
        </span>
        <span className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => onSave(model, build())}
            className="cursor-pointer rounded bg-sky-500 px-1.5 py-0.5 text-[10px] font-semibold text-slate-950"
          >
            {t("ledger.save")}
          </button>
          {custom && (
            <button
              type="button"
              onClick={() => onDelete(model)}
              className="cursor-pointer rounded border border-rose-500/35 bg-rose-500/15 px-1.5 py-0.5 text-[10px] text-rose-200"
            >
              {t("ledger.delete")}
            </button>
          )}
          <button
            type="button"
            onClick={onCancel}
            className="cursor-pointer rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-300"
          >
            {t("ledger.cancel")}
          </button>
        </span>
      </div>
    </div>
  );
}

function num(v: string): number {
  const n = Number.parseFloat(v);
  return Number.isFinite(n) && n >= 0 ? n : 0;
}
