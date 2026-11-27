import type { HudSnapshot, QuotaWindow } from "./types";

export function quotaUsedPct(window: QuotaWindow): number | null {
  const used = window.used_pct ??
    (window.remaining_pct == null ? null : 100 - window.remaining_pct) ??
    (window.used != null && window.limit != null && window.limit > 0
      ? (window.used / window.limit) * 100
      : null);
  return used != null && Number.isFinite(used) ? Math.max(0, Math.min(100, used)) : null;
}

export function quotaGlowMetric(snapshot: HudSnapshot): {
  ratio: number;
  provider?: string;
  label?: string;
} {
  const now = Date.now();
  let official: { ratio: number; provider: string; label: string } | undefined;
  for (const account of snapshot.accounts ?? []) {
    if (account.status !== "ok" || account.id.startsWith("relay:") ||
        now - account.updated_at_ms > 10 * 60_000 ||
        snapshot.account_analytics?.accounts[account.id]?.stale) continue;
    for (const window of account.windows) {
      if (window.resets_at_ms != null && window.resets_at_ms <= now) continue;
      const pct = quotaUsedPct(window);
      if (pct != null && (official == null || pct / 100 > official.ratio)) {
        official = { ratio: pct / 100, provider: account.provider, label: window.label };
      }
    }
  }
  return official ?? { ratio: snapshot.usage.budget_ratio };
}

export function formatQuantity(value: number): string {
  return value.toLocaleString(undefined, { maximumFractionDigits: 2 });
}

export function formatQuotaDuration(milliseconds: number): string | null {
  const minutes = Math.ceil(milliseconds / 60_000);
  if (minutes <= 0) return null;
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor((minutes % 1440) / 60);
  if (days > 0) return `${days}d ${hours}h`;
  if (hours > 0) return `${hours}h ${minutes % 60}m`;
  return `${minutes}m`;
}

