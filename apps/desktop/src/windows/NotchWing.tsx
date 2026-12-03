import type { ReactNode } from "react";
import {
  BarChart3,
  BellOff,
  ChevronDown,
  ChevronUp,
  PanelRight,
  Settings,
} from "lucide-react";
import { useI18n } from "../i18n";
import {
  AgentUsageMark,
  type RestingAgentItem,
} from "../components/usage-meter";
import type { AgentKind, SessionStatus, UsageStyle } from "../types";

export type BotRenderer = (props: {
  agent: AgentKind;
  mark?: string;
  status: SessionStatus;
  size: number;
  activity?: string;
  hasActiveTools?: boolean;
}) => ReactNode;

export function NotchEarSvg({
  side,
  fill,
}: {
  side: "left" | "right";
  fill: string;
}) {
  return (
    <svg
      width="16"
      height="16"
      viewBox="0 0 16 16"
      aria-hidden="true"
      className="pointer-events-none relative z-10 shrink-0 self-start"
    >
      {side === "left" ? (
        <path d="M16 0 L16 16 C16 7.163 8.837 0 0 0 Z" fill={fill} />
      ) : (
        <path d="M0 0 L0 16 C0 7.163 7.163 0 16 0 Z" fill={fill} />
      )}
    </svg>
  );
}

interface NotchAgentRowProps {
  agents: RestingAgentItem[];
  usageStyle: UsageStyle;
  markSize: number;
  logoSpacing: number;
  ringWidth: number;
  greyNumbers: boolean;
  greyNumberOpacity: number;
  light: boolean;
  livingBots: boolean;
  showBot?: boolean;
  reducedMotion: boolean;
  separatesAgents: boolean;
  focusAgent: AgentKind | null;
  onSelectAgent?: (agent: AgentKind) => void;
  onHoverAgent?: (agent: AgentKind | null) => void;
  renderBot?: BotRenderer;
}

/** Resting agent usage marks rendered inside the top-center Notch Dynamic Island. */
export function NotchAgentRow({
  agents,
  usageStyle,
  markSize,
  logoSpacing,
  ringWidth,
  greyNumbers,
  greyNumberOpacity,
  light,
  livingBots,
  showBot,
  reducedMotion,
  separatesAgents,
  focusAgent,
  onSelectAgent,
  onHoverAgent,
  renderBot,
}: NotchAgentRowProps) {
  const clampedSize = Math.max(18, Math.min(26, markSize));
  const gap = Math.max(4, Math.min(14, logoSpacing));
  const shown = agents.slice(0, 20);

  return (
    <div
      className="flex min-w-0 flex-1 items-center overflow-x-auto hud-scroll"
      style={{ gap }}
    >
      {shown.map((item) => (
        <AgentUsageMark
          key={item.agent}
          agent={item.agent}
          label={item.label}
          items={item.items}
          primaryLabel={item.primaryLabel}
          level={item.level}
          status={item.status}
          waitingCount={item.waiting}
          hasHighRisk={item.hasHighRisk}
          usageStyle={usageStyle}
          markSize={clampedSize}
          ringWidth={ringWidth}
          greyNumbers={greyNumbers}
          greyNumberOpacity={greyNumberOpacity}
          light={light}
          livingBots={livingBots}
          botMark={item.botMark}
          showBot={livingBots && (Boolean(showBot) || item.isWorking)}
          reducedMotion={reducedMotion}
          showNumber={shown.length <= 16 || usageStyle === "numbers"}
          activity={item.activity}
          hasActiveTools={item.activeTools}
          focused={separatesAgents && focusAgent === item.agent}
          onClick={() => onSelectAgent?.(item.agent)}
          onHover={(a) => {
            if (separatesAgents) onHoverAgent?.(a);
          }}
          renderBot={renderBot}
        />
      ))}
    </div>
  );
}

interface RightWingProps {
  pendingCount: number;
  hasHighRisk: boolean;
  arrivalActive: boolean;
  dnd: boolean;
  expanded: boolean;
  light: boolean;
}

export function NotchRightWing({
  pendingCount,
  hasHighRisk,
  arrivalActive,
  dnd,
  expanded,
  light,
}: RightWingProps) {
  const { t } = useI18n();
  const mutedInk = light ? "#6e6e73" : "#98989d";

  return (
    <div className="flex shrink-0 items-center gap-1.5">
      {dnd && (
        <span
          className="flex h-5 w-5 items-center justify-center rounded-md bg-amber-500/15 text-amber-400"
          title={t("rail.dnd_label")}
        >
          <BellOff className="h-3 w-3" />
        </span>
      )}
      {pendingCount > 0 && (
        <span
          className={`flex h-5 min-w-5 items-center justify-center rounded-full px-1.5 text-[10px] font-bold tabular-nums ${
            hasHighRisk
              ? "bg-rose-500 text-white hud-glow-pulse"
              : "bg-amber-400 text-slate-950"
          }`}
          title={t("rail.pending_count", { count: pendingCount })}
        >
          {pendingCount}
        </span>
      )}
      {arrivalActive && pendingCount === 0 && (
        <span className="h-2 w-2 rounded-full bg-sky-400 hud-glow-pulse" />
      )}
      <span style={{ color: mutedInk }}>
        {expanded ? (
          <ChevronUp className="h-3.5 w-3.5" />
        ) : (
          <ChevronDown className="h-3.5 w-3.5" />
        )}
      </span>
    </div>
  );
}

export function NotchQuickActions({
  onOpenStats,
  onOpenSettings,
  onSwitchSimple,
}: {
  onOpenStats: () => void;
  onOpenSettings: () => void;
  onSwitchSimple: () => void;
}) {
  const { t } = useI18n();
  return (
    <div className="flex items-center gap-1">
      <button
        type="button"
        onClick={onOpenStats}
        className="inline-flex cursor-pointer items-center gap-1 rounded-lg px-2 py-1 text-[10.5px] font-medium transition hover:opacity-100"
        style={{
          color: "var(--hud-text-secondary)",
          background: "var(--hud-surface-muted)",
        }}
        title={t("notch.open_stats")}
      >
        <BarChart3 className="h-3 w-3" />
        <span>{t("notch.stats_short")}</span>
      </button>
      <button
        type="button"
        onClick={onOpenSettings}
        className="inline-flex cursor-pointer items-center gap-1 rounded-lg px-2 py-1 text-[10.5px] font-medium transition hover:opacity-100"
        style={{
          color: "var(--hud-text-secondary)",
          background: "var(--hud-surface-muted)",
        }}
        title={t("notch.open_settings")}
      >
        <Settings className="h-3 w-3" />
        <span>{t("notch.settings_short")}</span>
      </button>
      <button
        type="button"
        onClick={onSwitchSimple}
        className="inline-flex cursor-pointer items-center gap-1 rounded-lg px-2 py-1 text-[10.5px] font-medium transition hover:opacity-100"
        style={{
          color: "var(--hud-text-secondary)",
          background: "var(--hud-surface-muted)",
        }}
        title={t("notch.switch_simple")}
      >
        <PanelRight className="h-3 w-3" />
        <span>{t("notch.simple_short")}</span>
      </button>
    </div>
  );
}
