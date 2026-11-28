import { useEffect, useRef, useState, type ReactNode } from "react";
import { RefreshCw } from "lucide-react";
import { api } from "../../api";
import { useI18n } from "../../i18n";
import type { PriceOrigin, TokenBreakdown } from "../../types";

export type TFn = (key: string, vars?: Record<string, string | number>) => string;

/** Token stack order bottom -> top, with the 5 distinguishable segment colors. */
export const TOKEN_PARTS = [
  ["cache_write", "#f59e0b"],
  ["input", "#38bdf8"],
  ["reasoning", "#a78bfa"],
  ["output", "#34d399"],
  ["cache_read", "#64748b"],
] as const;

export type TokenPartKey = (typeof TOKEN_PARTS)[number][0];

const ORIGIN_STYLES: Record<PriceOrigin, string> = {
  catalog: "bg-slate-500/15 text-slate-300 ring-slate-400/25",
  relay: "bg-sky-500/15 text-sky-300 ring-sky-400/30",
  multiplier: "bg-violet-500/15 text-violet-300 ring-violet-400/30",
  custom: "bg-amber-500/15 text-amber-300 ring-amber-400/30",
  local: "bg-emerald-500/15 text-emerald-300 ring-emerald-400/30",
};

export function fmtTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return `${Math.round(n)}`;
}

export function fmtRate(n: number): string {
  if (n >= 100) return n.toFixed(0);
  if (n >= 1) return n.toFixed(n % 1 === 0 ? 0 : 2);
  return n.toFixed(2);
}

const pad = (n: number) => String(n).padStart(2, "0");

export function fmtClock(ms: number): string {
  const d = new Date(ms);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export function fmtHM(ms: number): string {
  const d = new Date(ms);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function fmtDay(ms: number): string {
  const d = new Date(ms);
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

export function fmtBucketLabel(ms: number, range: string): string {
  const d = new Date(ms);
  if (range === "today") return fmtHM(ms);
  if (range === "last1y") return `${d.getFullYear()}-${pad(d.getMonth() + 1)}`;
  return fmtDay(ms);
}

export function relTime(ms: number, t: TFn): string {
  const diff = Date.now() - ms;
  if (diff < 60_000) return t("ledger.time_now");
  if (diff < 3_600_000) return t("ledger.time_min", { n: Math.floor(diff / 60_000) });
  if (diff < 86_400_000) return t("ledger.time_hour", { n: Math.floor(diff / 3_600_000) });
  return t("ledger.time_day", { n: Math.floor(diff / 86_400_000) });
}

/** Lazy-fetch a value on mount / when deps change; manual refresh via tick. */
export function useResource<T>(load: () => Promise<T>, deps: unknown[]) {
  const [data, setData] = useState<T | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [tick, setTick] = useState(0);
  const loadRef = useRef(load);
  loadRef.current = load;
  useEffect(() => {
    let alive = true;
    setLoading(true);
    setError(null);
    loadRef
      .current()
      .then((d) => {
        if (alive) setData(d);
      })
      .catch((e) => {
        if (alive) setError(String(e));
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [...deps, tick]);
  return { data, loading, error, refresh: () => setTick((x) => x + 1) };
}

/** Quiet-round heartbeat timestamp (hud://clock) as HH:MM:SS, or null before first tick. */
export function useClockLabel(): string | null {
  const [label, setLabel] = useState<string | null>(null);
  useEffect(() => {
    const sub = api.subscribeClock((ms) => setLabel(fmtClock(ms)));
    return () => {
      void sub.then((off) => off()).catch(() => {});
    };
  }, []);
  return label;
}

export function SectionHead({
  icon,
  title,
  hint,
  onRefresh,
  loading,
  children,
}: {
  icon: ReactNode;
  title: string;
  hint?: string;
  onRefresh?: () => void;
  loading?: boolean;
  children?: ReactNode;
}) {
  return (
    <div className="flex items-center justify-between gap-2">
      <span className="flex shrink-0 items-center gap-1.5 text-[11px] font-semibold text-slate-200">
        {icon}
        {title}
      </span>
      <span className="min-w-0 flex-1 truncate text-right text-[10.5px] tabular-nums text-slate-400">
        {hint}
      </span>
      <span className="flex shrink-0 items-center gap-1.5">
        {children}
        {onRefresh && (
          <button
            type="button"
            onClick={onRefresh}
            className="cursor-pointer rounded p-0.5 text-slate-400 hover:text-sky-300"
          >
            <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin text-sky-300" : ""}`} />
          </button>
        )}
      </span>
    </div>
  );
}

export function OriginBadge({ origin }: { origin: PriceOrigin }) {
  const { t } = useI18n();
  return (
    <span
      className={`shrink-0 rounded px-1 py-px text-[8.5px] font-medium ring-1 ${ORIGIN_STYLES[origin]}`}
    >
      {t(`ledger.origin_${origin}`)}
    </span>
  );
}

/** Inline SVG stacked token bar (cache_write/input/reasoning/output/cache_read bottom->top). */
export function MiniStackBar({
  tokens,
  max,
  w,
  h,
}: {
  tokens: TokenBreakdown;
  max: number;
  w: number;
  h: number;
}) {
  const scale = max > 0 ? h / max : 0;
  let y = h;
  const segs = TOKEN_PARTS.map(([key, color]) => {
    const sh = Math.max(0, tokens[key]) * scale;
    y -= sh;
    return { key, color, y, sh };
  }).filter((s) => s.sh > 0);
  if (segs.length === 0) {
    return (
      <svg width={w} height={h} className="shrink-0">
        <rect width={w} height={h} rx={1.5} fill="#1e293b" opacity={0.6} />
      </svg>
    );
  }
  return (
    <svg width={w} height={h} className="shrink-0">
      {segs.map((s) => (
        <rect
          key={s.key}
          x={0}
          y={s.y}
          width={w}
          height={Math.max(0.5, s.sh)}
          rx={1}
          fill={s.color}
        />
      ))}
    </svg>
  );
}
