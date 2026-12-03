import { clientId } from "../../clientIdentity";
import { getAgentMeta } from "../AgentBadge";
import { quotaUsedPct } from "../../quota";
import type {
  AccountQuotaView,
  AgentKind,
  HudSnapshot,
  QuotaDisplay,
  QuotaWindow,
  SessionStatus,
  SessionView,
} from "../../types";
import { MAX_USAGE_ITEMS, type RingItem } from "./arcs";

export type MarkLevel = "normal" | "warning" | "critical" | "stale";

export interface RestingAgentItem {
  agent: AgentKind;
  label: string;
  status: SessionStatus;
  working: number;
  waiting: number;
  hasHighRisk: boolean;
  activeTools: boolean;
  isWorking?: boolean;
  activity?: string;
  botMark?: string;
  level: MarkLevel;
  items: RingItem[];
  primaryLabel: string;
  hasQuota: boolean;
  balanceLabel: string | null;
  recentTokenLabel: string | null;
  accounts: AccountQuotaView[];
  sessions: SessionView[];
}

const STATUS_PRIORITY: Record<SessionStatus, number> = {
  waiting_approval: 5,
  error: 4,
  waiting_input: 3,
  running: 2,
  done: 1,
  idle: 0,
};

const STANDBY_AGENTS: readonly AgentKind[] = [
  "codex",
  "antigravity",
  "claude_code",
  "workbuddy",
];

const LEVEL_FILL_DARK: Record<Exclude<MarkLevel, "stale">, string> = {
  normal: "#3ddc84",
  warning: "#ffd23f",
  critical: "#ff453a",
};

const LEVEL_FILL_LIGHT: Record<Exclude<MarkLevel, "stale">, string> = {
  normal: "#1f9d4c",
  warning: "#c08000",
  critical: "#ff3b30",
};

const LEVEL_TEXT_LIGHT: Record<Exclude<MarkLevel, "stale">, string> = {
  normal: "#1e7e34",
  warning: "#946300",
  critical: "#d70015",
};

export function quotaLevelFromPct(
  usedPct: number | null,
  warnPct: number,
  dangerPct: number,
): MarkLevel {
  if (usedPct == null || !Number.isFinite(usedPct)) return "stale";
  if (usedPct >= dangerPct) return "critical";
  if (usedPct >= warnPct) return "warning";
  return "normal";
}

export function levelFillColor(level: MarkLevel, light: boolean): string {
  if (level === "stale") {
    return light ? "rgba(0, 0, 0, 0.28)" : "rgba(255, 255, 255, 0.32)";
  }
  return (light ? LEVEL_FILL_LIGHT : LEVEL_FILL_DARK)[level];
}

export function levelTextColor(level: MarkLevel, light: boolean): string {
  if (level === "stale") {
    return light ? "#6e6e73" : "#9a9aa0";
  }
  return light ? LEVEL_TEXT_LIGHT[level] : LEVEL_FILL_DARK[level];
}

export function displayQuotaPct(
  usedPct: number | null,
  display: QuotaDisplay,
): number | null {
  if (usedPct == null || !Number.isFinite(usedPct)) return null;
  const clamped = Math.max(0, Math.min(100, usedPct));
  return display === "remaining" ? 100 - clamped : clamped;
}

export function formatCompactTokens(tokens: number): string {
  if (!Number.isFinite(tokens) || tokens <= 0) return "0";
  if (tokens >= 1_000_000_000) return `${(tokens / 1_000_000_000).toFixed(1)}B`;
  if (tokens >= 1_000_000) {
    const m = tokens / 1_000_000;
    return `${m >= 10 ? Math.round(m) : m.toFixed(1)}M`;
  }
  if (tokens >= 1_000) {
    const k = tokens / 1_000;
    return `${k >= 100 ? Math.round(k) : k.toFixed(1)}K`;
  }
  return `${Math.round(tokens)}`;
}

export function formatCompactBalance(
  amount: number,
  currency: string | null,
): string {
  const code = (currency ?? "").toUpperCase();
  const abs = Math.abs(amount);
  const formatted =
    abs >= 100 ? String(Math.round(amount)) : abs >= 10 ? amount.toFixed(0) : amount.toFixed(1);
  if (code === "CNY" || code === "RMB") return `¥${formatted}`;
  if (code === "USD") return `$${formatted}`;
  if (code === "EUR") return `€${formatted}`;
  if (code === "JPY") return `¥${Math.round(amount)}`;
  return code ? `${formatted} ${code}` : formatted;
}

function sortWindows(
  windows: QuotaWindow[],
  shortestFirst: boolean,
  now: number,
): QuotaWindow[] {
  const copy = [...windows];
  if (!shortestFirst) return copy;
  return copy.sort((a, b) => {
    const aSpan = a.resets_at_ms != null ? a.resets_at_ms - now : Number.MAX_SAFE_INTEGER;
    const bSpan = b.resets_at_ms != null ? b.resets_at_ms - now : Number.MAX_SAFE_INTEGER;
    const aKey = aSpan > 0 ? aSpan : Number.MAX_SAFE_INTEGER - 1;
    const bKey = bSpan > 0 ? bSpan : Number.MAX_SAFE_INTEGER - 1;
    return aKey - bKey;
  });
}

function pickPrimaryAccount(
  accounts: AccountQuotaView[],
  now: number,
): AccountQuotaView | undefined {
  const active = accounts.filter((a) => a.status === "ok");
  const pool = active.length > 0 ? active : accounts;
  if (pool.length === 0) return undefined;
  let best = pool[0];
  let bestUsed = -1;
  for (const acc of pool) {
    for (const w of acc.windows) {
      if (w.resets_at_ms != null && w.resets_at_ms <= now) continue;
      const u = quotaUsedPct(w);
      if (u != null && u > bestUsed) {
        bestUsed = u;
        best = acc;
      }
    }
  }
  return best;
}

function recentTokensForAgent(
  snapshot: HudSnapshot,
  agent: AgentKind,
): number {
  const entry = snapshot.usage.by_agent.find((item) => item.key === agent);
  return entry?.total_tokens ?? 0;
}

/** Collects all visible agents for the resting HUD pill/notch strip in configured order. */
export function collectRestingAgents(
  snapshot: HudSnapshot,
  options?: {
    agentFilter?: AgentKind[];
    light?: boolean;
    now?: number;
  },
): RestingAgentItem[] {
  const light = options?.light ?? false;
  const now = options?.now ?? Date.now();
  const cfg = snapshot.config;
  const warnPct = cfg.glow_warn_pct ?? 70;
  const dangerPct = cfg.glow_danger_pct ?? 90;
  const quotaDisplay: QuotaDisplay = cfg.quota_display ?? "used";
  const shortestFirst = Boolean(cfg.shortest_window_first);

  const discovered: AgentKind[] = [];
  const addAgent = (kind: AgentKind) => {
    if (!discovered.includes(kind)) discovered.push(kind);
  };

  for (const acc of snapshot.accounts ?? []) {
    if (acc.status === "ok" || acc.windows.length > 0 || acc.balance != null) {
      addAgent(acc.agent);
    }
  }
  for (const sess of snapshot.sessions ?? []) {
    addAgent(sess.agent);
  }
  if (discovered.length === 0) {
    for (const fallback of STANDBY_AGENTS) addAgent(fallback);
  }

  const filter = options?.agentFilter ?? [];
  const filtered =
    filter.length > 0
      ? discovered.filter((a) => filter.includes(a))
      : discovered;
  const visible = filtered.length > 0 ? filtered : discovered;

  const order = cfg.agent_order ?? [];
  const rank = (agent: AgentKind) => {
    const idx = order.indexOf(agent);
    return idx >= 0 ? idx : order.length;
  };
  const ordered = [...visible].sort((a, b) => rank(a) - rank(b));

  return ordered.map((agent) => {
    const meta = getAgentMeta(agent);
    const sessions = (snapshot.sessions ?? []).filter((s) => s.agent === agent);
    const accounts = (snapshot.accounts ?? []).filter((a) => a.agent === agent);
    const approvals = (snapshot.approvals ?? []).filter((a) => a.agent === agent);

    const topSession = [...sessions].sort(
      (a, b) => STATUS_PRIORITY[b.status] - STATUS_PRIORITY[a.status],
    )[0];
    const status: SessionStatus =
      approvals.length > 0
        ? "waiting_approval"
        : (topSession?.status ?? "idle");

    const primaryAccount = pickPrimaryAccount(accounts, now);
    const orderedWindows = primaryAccount
      ? sortWindows(primaryAccount.windows, shortestFirst, now)
      : [];

    const items: RingItem[] = orderedWindows.slice(0, MAX_USAGE_ITEMS).map((w) => {
      const expired = w.resets_at_ms != null && w.resets_at_ms <= now;
      const used = expired ? 0 : quotaUsedPct(w);
      const level = quotaLevelFromPct(used, warnPct, dangerPct);
      return {
        percent: displayQuotaPct(used, quotaDisplay),
        color: levelFillColor(level, light),
      };
    });

    let tightestUsed: number | null = null;
    for (const w of orderedWindows) {
      const expired = w.resets_at_ms != null && w.resets_at_ms <= now;
      const u = expired ? 0 : quotaUsedPct(w);
      if (u != null && (tightestUsed == null || u > tightestUsed)) {
        tightestUsed = u;
      }
    }

    const chosenWindow = shortestFirst ? orderedWindows[0] : undefined;
    const chosenUsed = chosenWindow
      ? (chosenWindow.resets_at_ms != null && chosenWindow.resets_at_ms <= now
          ? 0
          : quotaUsedPct(chosenWindow))
      : tightestUsed;
    const shownPct = displayQuotaPct(chosenUsed, quotaDisplay);

    const balanceAccount = accounts.find((a) => a.balance != null);
    const balanceLabel =
      balanceAccount && balanceAccount.balance != null
        ? formatCompactBalance(balanceAccount.balance, balanceAccount.balance_currency)
        : null;

    const recentTok = recentTokensForAgent(snapshot, agent);
    const recentTokenLabel = recentTok > 0 ? formatCompactTokens(recentTok) : null;

    const hasQuota = shownPct != null;
    const primaryLabel = hasQuota
      ? `${Math.round(shownPct)}%`
      : balanceLabel ?? recentTokenLabel ?? "--";

    const isStale =
      primaryAccount != null &&
      Boolean(snapshot.account_analytics?.accounts[primaryAccount.id]?.stale);
    const level: MarkLevel =
      isStale || !hasQuota
        ? balanceLabel
          ? "normal"
          : "stale"
        : quotaLevelFromPct(tightestUsed, warnPct, dangerPct);

    const working = sessions.filter((s) => s.status === "running").length;
    const waiting = approvals.length;
    const activeTools = sessions.some((s) => (s.active_tools?.length ?? 0) > 0);
    const isWorking =
      status === "running" ||
      status === "waiting_approval" ||
      status === "waiting_input" ||
      activeTools ||
      waiting > 0 ||
      working > 0;

    return {
      agent,
      label: meta.label,
      status,
      working,
      waiting,
      hasHighRisk:
        approvals.some((a) => a.risk_level === "high") ||
        sessions.some((s) => Boolean(s.rate_limited)),
      activeTools,
      isWorking,
      activity: topSession?.activity,
      botMark: clientId(agent, topSession?.client_surface),
      level,
      items,
      primaryLabel,
      hasQuota,
      balanceLabel,
      recentTokenLabel,
      accounts,
      sessions,
    };
  });
}
