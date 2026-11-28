import { useState } from "react";
import { Check } from "lucide-react";
import { useI18n } from "../../i18n";

/** Editable relay multiplier rows (0.01 .. 100), saved per row. */
export function RelayMultipliers({
  hosts,
  multipliers,
  onSave,
}: {
  hosts: string[];
  multipliers: Record<string, number>;
  onSave: (next: Record<string, number>) => void;
}) {
  return (
    <div className="space-y-1">
      {hosts.map((host) => (
        <RelayRow
          key={host}
          host={host}
          value={multipliers[host] ?? 1}
          onSave={(mult) => onSave({ ...multipliers, [host]: mult })}
        />
      ))}
    </div>
  );
}

function RelayRow({
  host,
  value,
  onSave,
}: {
  host: string;
  value: number;
  onSave: (mult: number) => void;
}) {
  const { t } = useI18n();
  const [input, setInput] = useState(String(value));

  const commit = () => {
    const n = Number.parseFloat(input);
    if (!Number.isFinite(n)) return;
    onSave(Math.min(100, Math.max(0.01, n)));
  };

  return (
    <div className="flex items-center justify-between gap-2 text-[10.5px]">
      <span className="min-w-0 truncate text-slate-300">{host}</span>
      <span className="flex shrink-0 items-center gap-1">
        <input
          type="number"
          step="0.01"
          min="0.01"
          max="100"
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") commit();
          }}
          className="w-14 rounded border border-slate-700 bg-slate-950 px-1 py-0.5 text-right text-[10px] tabular-nums text-slate-100"
        />
        <button
          type="button"
          onClick={commit}
          title={t("ledger.save")}
          className="cursor-pointer rounded p-0.5 text-slate-400 hover:text-emerald-300"
        >
          <Check className="h-3 w-3" />
        </button>
      </span>
    </div>
  );
}
