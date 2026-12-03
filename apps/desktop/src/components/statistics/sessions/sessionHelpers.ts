import type { SessionUsageRef, SessionView, TokenBreakdown } from "../../../types";

const DAY_MS = 86_400_000;

export function cleanDisplayPath(raw: string | null | undefined): string {
  if (!raw) return "";
  const cleaned = raw.trim().replace(/^\\\\\?\\/, "");
  if (!cleaned || cleaned === "未知项目" || cleaned === "unassigned") return "";
  return cleaned;
}

export function folderTail(raw: string | null | undefined): string {
  const cleaned = cleanDisplayPath(raw);
  if (!cleaned) return "";
  const parts = cleaned.split(/[\\/]/).filter(Boolean);
  return parts.at(-1) ?? cleaned;
}

export function resolveSessionPath(
  ref: SessionUsageRef,
  live?: SessionView | null,
): string {
  return (
    cleanDisplayPath(live?.cwd) ||
    cleanDisplayPath(ref.cwd) ||
    cleanDisplayPath(ref.project)
  );
}

const GENERIC_TITLES = new Set([
  "untitled",
  "new chat",
  "new session",
  "conversation",
  "chat",
  "session",
  "codex",
  "claude",
  "claude code",
  "cursor",
  "antigravity",
  "workbuddy",
  "opencode",
  "gemini",
  "gemini cli",
  "zcode",
  "grok",
  "grok cli",
  "deepseek",
  "copilot",
  "新对话",
  "新会话",
  "未命名",
  "未命名会话",
  "未知项目",
  "unassigned",
]);

export function cleanSessionTitle(raw: string | null | undefined): string {
  if (!raw) return "";
  return raw.replace(/\s+/g, " ").trim();
}

export function isGenericSessionTitle(
  title: string,
  sessionId?: string | null,
): boolean {
  const normalized = cleanSessionTitle(title).toLowerCase();
  if (!normalized) return true;
  if (GENERIC_TITLES.has(normalized)) return true;
  if (sessionId) {
    const sid = sessionId.trim().toLowerCase();
    if (sid && (normalized === sid || (normalized.length >= 8 && sid.startsWith(normalized)))) {
      return true;
    }
  }
  return false;
}

export function resolveSessionTitle(
  ref: SessionUsageRef,
  live?: SessionView | null,
): string {
  const liveTitle =
    live && live.source !== "process" ? cleanSessionTitle(live.title) : "";
  const stored = cleanSessionTitle(ref.title);
  if (liveTitle && !isGenericSessionTitle(liveTitle, ref.session_id)) {
    return liveTitle;
  }
  if (stored && !isGenericSessionTitle(stored, ref.session_id)) {
    return stored;
  }
  if (liveTitle) return liveTitle;
  if (stored) return stored;
  const folder = folderTail(resolveSessionPath(ref, live));
  if (folder) return folder;
  return ref.session_id.slice(0, 12);
}

export function fmtCompactTok(n: number): string {
  if (!Number.isFinite(n) || n <= 0) return "0";
  if (n >= 10_000_000) return `${Math.round(n / 1_000_000)}M`;
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${Math.round(n / 1_000)}k`;
  return `${Math.round(n)}`;
}

export function fmtExactTok(n: number): string {
  return Math.round(Math.max(0, n)).toLocaleString();
}

export function tokensNoCacheRead(t: TokenBreakdown): number {
  return t.input + t.output + t.reasoning + t.cache_write;
}

export function fmtRelativeAge(
  ms: number,
  now: number,
  t: (k: string, v?: Record<string, string | number>) => string,
): string {
  const secs = Math.max(0, Math.floor((now - ms) / 1000));
  if (secs < 60) return t("session.age_sec", { n: Math.max(1, secs) });
  const mins = Math.floor(secs / 60);
  if (mins < 60) return t("session.age_min", { n: mins });
  const hours = Math.floor(mins / 60);
  if (hours < 48) return t("session.age_hour", { n: hours });
  return `${Math.floor(hours / 24)}d`;
}

export function fmtStartedWeekday(ms: number, lang: string): string {
  const d = new Date(ms);
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  const wd = new Intl.DateTimeFormat(lang || undefined, { weekday: "short" }).format(d);
  return `${wd}${hh}:${mm}`;
}

export function fmtDurationMin(firstMs: number, lastMs: number): string {
  const mins = Math.max(1, Math.round((lastMs - firstMs) / 60_000));
  if (mins >= 60) {
    const h = Math.floor(mins / 60);
    const m = mins % 60;
    return m > 0 ? `${h}h ${m}m` : `${h}h`;
  }
  return `${mins}m`;
}

export type DateBucket = "today" | "yesterday" | "earlier";

export function dateBucketFor(ms: number, now: number): DateBucket {
  const d = new Date(ms);
  const cur = new Date(now);
  const startToday = new Date(cur.getFullYear(), cur.getMonth(), cur.getDate()).getTime();
  if (ms >= startToday) return "today";
  if (ms >= startToday - DAY_MS) return "yesterday";
  const sameDay =
    d.getFullYear() === cur.getFullYear() &&
    d.getMonth() === cur.getMonth() &&
    d.getDate() === cur.getDate();
  return sameDay ? "today" : "earlier";
}

export const SESSION_COLORS = {
  input: "#e5e5e7",
  reasoning: "#f59e0b",
  output: "#fb7185",
  cache_read: "#2dd4bf",
  cache_write: "#818cf8",
} as const;
