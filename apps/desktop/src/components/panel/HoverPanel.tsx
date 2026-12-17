import { memo, useEffect, useMemo, useState, type ReactNode } from "react";
import { X } from "lucide-react";
import { api } from "../../api";
import { useI18n } from "../../i18n";
import type { AgentKind, HudSnapshot } from "../../types";
import { AgentIcon, getAgentMeta } from "../AgentBadge";
import { AttentionInbox } from "../AttentionInbox";
import { InteractionCards } from "../InteractionCards";
import {
  DENSITY_METRICS,
  getPanelPalette,
  panelCardStyle,
} from "./panelTheme";
import { PanelFooter } from "./PanelFooter";
import { PlanValueSection } from "./PlanValueSection";
import { QuotaBlocks } from "./QuotaBlocks";
import { QuotaHistorySection } from "./QuotaHistorySection";
import { SessionsSection } from "./SessionsSection";
import { TokenChartSection } from "./TokenChartSection";

export interface HoverPanelProps {
  snapshot: HudSnapshot;
  focusAgent?: AgentKind | null;
  agentFilter?: AgentKind[];
  light: boolean;
  preview?: boolean;
  onClearFocus?: () => void;
  onJump?: (sessionId: string) => Promise<boolean>;
  onError?: (error: string) => void;
  onOpenSettings?: () => void;
  onOpenStats?: (tab?: string) => void;
  onRefresh?: () => Promise<unknown>;
  footerLeftExtras?: ReactNode;
}

const DEFAULT_SECTIONS = ["blocks", "tokens", "sessions"];

function latestAccountReadAt(snapshot: HudSnapshot): number | null {
  let latest: number | null = null;
  for (const acc of snapshot.accounts ?? []) {
    if (acc.updated_at_ms > 0 && (latest == null || acc.updated_at_ms > latest)) {
      latest = acc.updated_at_ms;
    }
  }
  return latest ?? snapshot.generated_at_ms ?? null;
}

/**
 * Primary Agent HUD 0.7.1 HoverPanel:
 * - Prominent `InteractionCards` at top when approvals/replies need attention
 * - Modular bento cards ordered by `config.panel_sections`
 * - Minimal 3-part `PanelFooter`
 */
export const HoverPanel = memo(function HoverPanel({
  snapshot,
  focusAgent,
  agentFilter,
  light,
  preview = false,
  onClearFocus,
  onJump,
  onError,
  onOpenSettings,
  onOpenStats,
  onRefresh,
  footerLeftExtras,
}: HoverPanelProps) {
  const { t } = useI18n();
  const colors = getPanelPalette(light);
  const density =
    DENSITY_METRICS[snapshot.config.panel_density ?? "normal"] ??
    DENSITY_METRICS.normal;

  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(id);
  }, []);

  const sections = useMemo(() => {
    const configured = snapshot.config.panel_sections;
    return configured && configured.length > 0 ? configured : DEFAULT_SECTIONS;
  }, [snapshot.config.panel_sections]);

  const showRequests = snapshot.config.show_requests ?? true;
  const showMessages = snapshot.config.show_messages ?? true;
  const hasApprovals = showRequests && snapshot.approvals.length > 0;
  const hasReplies =
    showMessages &&
    snapshot.sessions.some((s) => s.reply_preview && !s.reply_preview.dismissed);
  const hasReceipts = (snapshot.native_receipts?.length ?? 0) > 0;
  const showInteractions = hasApprovals || hasReplies || hasReceipts;

  const filteredSnapshot = useMemo<HudSnapshot>(() => {
    if (showRequests && showMessages) return snapshot;
    return {
      ...snapshot,
      approvals: showRequests ? snapshot.approvals : [],
      sessions: showMessages
        ? snapshot.sessions
        : snapshot.sessions.map((s) => ({ ...s, reply_preview: null })),
    };
  }, [snapshot, showRequests, showMessages]);

  const readAtMs = useMemo(() => latestAccountReadAt(snapshot), [snapshot]);

  const handleJump =
    onJump ??
    (async (sessionId: string) => {
      try {
        await api.jumpToSession(sessionId);
        return true;
      } catch (err) {
        onError?.(String(err));
        return false;
      }
    });

  const handleSessionJump = async (
    sessionId: string,
    opts?: { agent?: AgentKind; cwd?: string | null },
  ) => {
    if (preview) return false;
    if (opts?.agent || opts?.cwd) {
      try {
        await api.jumpToSession(sessionId, opts);
        return true;
      } catch (err) {
        onError?.(String(err));
        return false;
      }
    }
    return handleJump(sessionId);
  };

  return (
    <div
      data-density={snapshot.config.panel_density ?? "normal"}
      className="flex min-h-0 flex-1 flex-col"
      style={{
        gap: density.section,
        color: colors.text,
      }}
    >
      <div className="hud-scroll min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-2.5 pt-2.5 pb-1">
        <div className="flex flex-col" style={{ gap: density.section }}>
          {focusAgent && (
            <div
              className="flex items-center justify-between gap-2 text-[11.5px]"
              style={panelCardStyle(colors, DENSITY_METRICS.compact)}
            >
              <span className="inline-flex min-w-0 items-center gap-1.5">
                <AgentIcon agent={focusAgent} size={13} light={light} />
                <strong className="truncate font-semibold" style={{ color: colors.text }}>
                  {getAgentMeta(focusAgent).label}
                </strong>
              </span>
              {onClearFocus && (
                <button
                  type="button"
                  onClick={onClearFocus}
                  className="inline-flex cursor-pointer items-center gap-0.5 rounded border-0 bg-transparent px-1 py-0.5 text-[10.5px]"
                  style={{ color: colors.secondary }}
                  title={t("drawer.filter_all")}
                >
                  <span>{t("drawer.filter_all")}</span>
                  <X className="h-3 w-3" />
                </button>
              )}
            </div>
          )}

          {!preview && <AttentionInbox light={light} showRequests={showRequests} showMessages={showMessages} />}
          {showInteractions && (
            <div className="prism-inbox prism-native" data-light={light}>
              <InteractionCards
                snapshot={filteredSnapshot}
                onJump={handleJump}
                onError={onError ?? (() => {})}
              />
            </div>
          )}

          {sections.map((sectionId) => {
            if (sectionId === "blocks") {
              return (
                <QuotaBlocks
                  key="blocks"
                  snapshot={snapshot}
                  focusAgent={focusAgent}
                  agentFilter={agentFilter}
                  light={light}
                  density={density}
                  now={now}
                  onStats={onOpenStats ? () => onOpenStats("quotas") : undefined}
                />
              );
            }
            if (sectionId === "tokens") {
              return (
                <TokenChartSection
                  key="tokens"
                  snapshot={snapshot}
                  focusAgent={focusAgent}
                  light={light}
                  density={density}
                  preview={preview}
                  onStats={onOpenStats ? () => onOpenStats("overview") : undefined}
                />
              );
            }
            if (sectionId === "sessions") {
              return (
                <SessionsSection
                  key="sessions"
                  snapshot={snapshot}
                  focusAgent={focusAgent}
                  agentFilter={agentFilter}
                  light={light}
                  density={density}
                  now={now}
                  preview={preview}
                  onJump={(id, opts) => void handleSessionJump(id, opts)}
                  onOpenSessions={
                    onOpenStats ? () => onOpenStats("sessions") : undefined
                  }
                />
              );
            }
            if (sectionId === "quotaHistory") {
              return (
                <QuotaHistorySection
                  key="quotaHistory"
                  snapshot={snapshot}
                  focusAgent={focusAgent}
                  agentFilter={agentFilter}
                  light={light}
                  density={density}
                />
              );
            }
            if (sectionId === "planValue") {
              return (
                <PlanValueSection
                  key="planValue"
                  snapshot={snapshot}
                  focusAgent={focusAgent}
                  agentFilter={agentFilter}
                  light={light}
                  density={density}
                />
              );
            }
            return null;
          })}
        </div>
      </div>

      <div className="px-2 pb-1.5">
        <PanelFooter
          light={light}
          readAtMs={readAtMs}
          onOpenSettings={onOpenSettings}
          onOpenStats={onOpenStats ? () => onOpenStats() : undefined}
          onRefresh={onRefresh}
          leftExtras={footerLeftExtras}
        />
      </div>
    </div>
  );
});
