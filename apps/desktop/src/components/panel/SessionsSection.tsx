import { useEffect, useMemo, useState } from "react";
import { api } from "../../api";
import { useI18n } from "../../i18n";
import type { SessionUsageRef } from "../../ledgerTypes";
import type { AgentKind, HudSnapshot, SessionStatus, SessionView } from "../../types";
import { AgentIcon, STATUS_META } from "../AgentBadge";
import { fmtTokens } from "../ledger/common";
import {
  cleanDisplayPath,
  cleanSessionTitle,
  folderTail,
  isGenericSessionTitle,
} from "../statistics/sessions/sessionHelpers";
import {
  DENSITY_METRICS,
  getPanelPalette,
  panelCardStyle,
  type DensitySpec,
} from "./panelTheme";

const DAY_MS = 86_400_000;
const WEEK_MS = 7 * DAY_MS;

function formatShortAge(
  updatedAtMs: number,
  now: number,
  t: (key: string, vars?: Record<string, string | number>) => string,
): string {
  const secs = Math.max(0, Math.floor((now - updatedAtMs) / 1000));
  if (secs < 60) return t("session.age_sec", { n: secs });
  const mins = Math.floor(secs / 60);
  if (mins < 60) return t("session.age_min", { n: mins });
  return t("session.age_hour", { n: Math.floor(mins / 60) });
}

function formatCompactSessionTokens(tokens: number): string {
  if (tokens >= 10_000_000) return `${Math.round(tokens / 1_000_000)}M tok`;
  return `${fmtTokens(tokens)} tok`;
}

function pickBestTitle(
  live: SessionView | undefined,
  refTitle: string | null | undefined,
  sessionId: string,
  folder: string | null,
  untitledFallback: string,
): string {
  const liveTitle =
    live && live.source !== "process" ? cleanSessionTitle(live.title) : "";
  const stored = cleanSessionTitle(refTitle);
  if (liveTitle && !isGenericSessionTitle(liveTitle, sessionId)) return liveTitle;
  if (stored && !isGenericSessionTitle(stored, sessionId)) return stored;
  if (liveTitle) return liveTitle;
  if (stored) return stored;
  if (folder) return folder;
  return sessionId.slice(0, 12) || untitledFallback;
}

interface MergedSessionRow {
  key: string;
  id: string;
  agent: AgentKind;
  title: string;
  cwd: string | null;
  folder: string | null;
  tokens: number;
  lastAtMs: number;
  status: SessionStatus | null;
  isLive: boolean;
}

/**
 * Compact Agent HUD 0.7.1 sessions card:
 * merges live sessions with SQLite ledger conversation history, displaying
 * real session titles with generous width, project folder tails, and token totals.
 */
export function SessionsSection({
  snapshot,
  focusAgent,
  agentFilter,
  light,
  density = DENSITY_METRICS.normal,
  now,
  limit = 10,
  preview = false,
  onJump,
  onOpenSessions,
}: {
  snapshot: HudSnapshot;
  focusAgent?: AgentKind | null;
  agentFilter?: AgentKind[];
  light: boolean;
  density?: DensitySpec;
  now: number;
  limit?: number;
  preview?: boolean;
  onJump?: (
    sessionId: string,
    opts?: { agent?: AgentKind; cwd?: string | null },
  ) => void;
  onOpenSessions?: () => void;
}) {
  const { t } = useI18n();
  const colors = getPanelPalette(light);
  const [ledgerRows, setLedgerRows] = useState<SessionUsageRef[]>([]);

  const sessionCount = snapshot.sessions?.length ?? 0;
  const snapshotBucket = Math.floor((snapshot.generated_at_ms ?? now) / 15_000);

  useEffect(() => {
    if (preview) return;
    let active = true;
    void api
      .ledgerSessionUsage(160)
      .then((rows) => {
        if (active && Array.isArray(rows)) setLedgerRows(rows);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [preview, sessionCount, snapshotBucket]);

  const { rows, periodKey } = useMemo(() => {
    const liveAll = snapshot.sessions ?? [];
    const hasRealLive = liveAll.some((s) => s.source !== "process");
    const hasRealSources = hasRealLive || ledgerRows.length > 0;
    const eligibleLive = hasRealSources
      ? liveAll.filter((s) => s.source !== "process")
      : liveAll;

    const liveMap = new Map<string, SessionView>();
    for (const s of eligibleLive) {
      liveMap.set(`${s.agent}:${s.id}`, s);
    }

    const merged = new Map<string, MergedSessionRow>();

    for (const ref of ledgerRows) {
      if (ref.parent_session_id) continue;
      const key = `${ref.agent}:${ref.session_id}`;
      const live = liveMap.get(key);
      const cwd =
        cleanDisplayPath(live?.cwd) ||
        cleanDisplayPath(ref.cwd) ||
        cleanDisplayPath(ref.project) ||
        null;
      const folder = folderTail(cwd) || null;
      const title = pickBestTitle(
        live,
        ref.title,
        ref.session_id,
        folder,
        t("hover.sessions_untitled"),
      );
      merged.set(key, {
        key,
        id: ref.session_id,
        agent: ref.agent,
        title,
        cwd,
        folder: folder && folder !== title ? folder : null,
        tokens: ref.total_tokens,
        lastAtMs: Math.max(live?.updated_at_ms ?? 0, ref.last_at_ms),
        status: live?.status ?? null,
        isLive: Boolean(live),
      });
    }

    for (const s of eligibleLive) {
      const key = `${s.agent}:${s.id}`;
      if (merged.has(key)) continue;
      const cwd = cleanDisplayPath(s.cwd) || null;
      const folder = folderTail(cwd) || null;
      const title = pickBestTitle(
        s,
        null,
        s.id,
        folder,
        t("hover.sessions_untitled"),
      );
      merged.set(key, {
        key,
        id: s.id,
        agent: s.agent,
        title,
        cwd,
        folder: folder && folder !== title ? folder : null,
        tokens: 0,
        lastAtMs: s.updated_at_ms,
        status: s.status,
        isLive: true,
      });
    }

    const filtered = [...merged.values()]
      .filter((row) => {
        if (focusAgent && row.agent !== focusAgent) return false;
        if (agentFilter && agentFilter.length > 0 && !agentFilter.includes(row.agent)) {
          return false;
        }
        return true;
      })
      .sort((a, b) => b.lastAtMs - a.lastAtMs);

    const last24h = filtered.filter((r) => now - r.lastAtMs <= DAY_MS);
    if (last24h.length >= Math.min(limit, 6)) {
      return { rows: last24h, periodKey: "hover.sessions_last_24h" };
    }
    const last7d = filtered.filter((r) => now - r.lastAtMs <= WEEK_MS);
    if (last7d.length > 0) {
      return {
        rows: last7d,
        periodKey:
          last24h.length === last7d.length
            ? "hover.sessions_last_24h"
            : "hover.sessions_last_7d",
      };
    }
    return { rows: filtered, periodKey: "hover.sessions_last_7d" };
  }, [snapshot.sessions, ledgerRows, focusAgent, agentFilter, now, limit, t]);

  const shown = rows.slice(0, limit);
  const remaining = Math.max(0, rows.length - shown.length);

  return (
    <section
      data-hud-section="sessions"
      className="flex flex-col"
      style={{
        ...panelCardStyle(colors, density),
        gap: density.session,
      }}
    >
      <button
        type="button"
        onClick={onOpenSessions}
        disabled={!onOpenSessions}
        className="flex w-full items-baseline justify-between gap-2 border-0 bg-transparent p-0 text-left"
        style={{ cursor: onOpenSessions ? "pointer" : "default" }}
      >
        <strong className="text-[12.5px] font-semibold" style={{ color: colors.text }}>
          {t("stats.tab_sessions_short")}
        </strong>
        <span
          className="hud-tabular text-[11px]"
          style={{ color: colors.secondary }}
        >
          {t(periodKey)}
        </span>
      </button>

      {shown.length > 0 ? (
        <div className="flex flex-col" style={{ gap: Math.max(2, density.session - 1) }}>
          <div
            className="hud-scroll flex max-h-[268px] flex-col overflow-y-auto pr-0.5"
            style={{ gap: Math.max(2, density.session - 2) }}
          >
            {shown.map((row) => {
              const sMeta = row.status ? STATUS_META[row.status] : null;
              return (
                <button
                  key={row.key}
                  type="button"
                  data-hud-session={row.id}
                  onClick={() =>
                    onJump
                      ? onJump(row.id, { agent: row.agent, cwd: row.cwd })
                      : onOpenSessions?.()
                  }
                  title={`${row.title}${row.cwd ? ` · ${row.cwd}` : row.folder ? ` · ${row.folder}` : ""}`}
                  className="flex w-full shrink-0 cursor-pointer items-center gap-1.5 rounded-md border-0 bg-transparent px-1 py-[3px] text-left transition-colors hover:opacity-90"
                  style={{ color: colors.secondary, fontSize: 12, lineHeight: "15px" }}
                >
                  <span className="relative inline-flex h-3.5 w-3.5 shrink-0 items-center justify-center">
                    <AgentIcon agent={row.agent} size={14} light={light} />
                    {sMeta && row.isLive && (
                      <span
                        className={`absolute -right-0.5 -bottom-0.5 h-1.5 w-1.5 rounded-full ${sMeta.dotClass}`}
                      />
                    )}
                  </span>
                  <span className="flex min-w-0 flex-1 items-baseline gap-1">
                    <span
                      className="min-w-0 flex-1 truncate font-medium"
                      style={{ color: colors.text }}
                    >
                      {row.title}
                    </span>
                    {row.folder && (
                      <span
                        className="shrink truncate text-[10.5px]"
                        style={{ color: colors.tertiary, maxWidth: "26%" }}
                      >
                        · {row.folder}
                      </span>
                    )}
                  </span>
                  <span
                    className="hud-tabular shrink-0 text-[10.5px] whitespace-nowrap"
                    style={{ color: colors.secondary }}
                  >
                    {row.tokens > 0
                      ? formatCompactSessionTokens(row.tokens)
                      : formatShortAge(row.lastAtMs, now, t)}
                  </span>
                </button>
              );
            })}
          </div>
          {remaining > 0 && (
            <button
              type="button"
              onClick={onOpenSessions}
              className="cursor-pointer self-start border-0 bg-transparent px-1 text-[11px]"
              style={{ color: colors.secondary }}
            >
              {t("hover.sessions_more", { count: remaining })}
            </button>
          )}
        </div>
      ) : (
        <div className="text-[11.5px]" style={{ color: colors.tertiary }}>
          {t("live.empty_title")}
        </div>
      )}
    </section>
  );
}
