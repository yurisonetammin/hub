import type { MouseEvent as ReactMouseEvent, PointerEvent as ReactPointerEvent, ReactNode } from "react";
import type { AgentKind, SessionStatus, UsageStyle } from "../../types";
import { AgentIcon, STATUS_META, getAgentMeta } from "../AgentBadge";
import { BotMark } from "../BotMark";
import {
  isRingStyle,
  simpleLogoSize,
  simpleRingSpec,
  usageArcs,
  type RingItem,
} from "./arcs";
import { MarkBars } from "./UsageBars";
import { MarkRing } from "./UsageRing";
import { levelTextColor, type MarkLevel } from "./restingAgents";

export interface AgentUsageMarkProps {
  agent: AgentKind;
  label?: string;
  items: RingItem[];
  primaryLabel: string;
  level?: MarkLevel;
  status?: SessionStatus;
  waitingCount?: number;
  hasHighRisk?: boolean;
  usageStyle: UsageStyle;
  markSize: number;
  ringWidth: number;
  greyNumbers?: boolean;
  greyNumberOpacity?: number;
  light: boolean;
  livingBots?: boolean;
  showBot?: boolean;
  botMark?: string;
  reducedMotion?: boolean;
  showNumber?: boolean;
  activity?: string;
  hasActiveTools?: boolean;
  focused?: boolean;
  interactive?: boolean;
  title?: string;
  onClick?: (event: ReactMouseEvent<HTMLButtonElement>) => void;
  onPointerDown?: (event: ReactPointerEvent<HTMLButtonElement>) => void;
  onHover?: (agent: AgentKind | null) => void;
  renderBot?: (props: {
    agent: AgentKind;
    mark?: string;
    status: SessionStatus;
    size: number;
    activity?: string;
    hasActiveTools?: boolean;
  }) => ReactNode;
}

/**
 * Reusable single-agent HUD mark matching Agent HUD 0.7.1.
 * Shared by the live Simple/Notch resting strip AND Phase 3 Settings previews.
 */
export function AgentUsageMark({
  agent,
  label,
  items,
  primaryLabel,
  level = "normal",
  status = "idle",
  waitingCount = 0,
  hasHighRisk = false,
  usageStyle,
  markSize,
  ringWidth,
  greyNumbers = false,
  greyNumberOpacity = 0.65,
  light,
  livingBots = false,
  showBot,
  botMark,
  reducedMotion = false,
  showNumber = true,
  activity,
  hasActiveTools = false,
  focused = false,
  interactive = true,
  title,
  onClick,
  onPointerDown,
  onHover,
  renderBot,
}: AgentUsageMarkProps) {
  const size = Math.max(16, Math.min(60, Math.round(markSize)));
  const stroke = Math.max(1, Math.min(4, ringWidth));
  const ringActive = isRingStyle(usageStyle);
  const arcs = ringActive
    ? usageArcs(usageStyle, Math.max(1, items.length), simpleRingSpec(size, stroke))
    : [];
  const logoSize = ringActive
    ? Math.round(simpleLogoSize(size, arcs))
    : Math.max(12, Math.round(size * 0.76));

  const fontSize = Math.max(9.5, Math.min(13, Math.round(size * 0.48)));
  const labelGap = Math.max(3, Math.round(size * 0.22));
  const numberColor = greyNumbers
    ? light
      ? `rgba(29, 29, 31, ${Math.max(0.25, Math.min(1, greyNumberOpacity))})`
      : `rgba(245, 245, 247, ${Math.max(0.25, Math.min(1, greyNumberOpacity))})`
    : levelTextColor(level, light);

  const showDot =
    status === "running" ||
    status === "waiting_approval" ||
    status === "waiting_input" ||
    status === "error" ||
    hasHighRisk;
  const dotClass =
    hasHighRisk || status === "error"
      ? "bg-rose-500 hud-glow-pulse"
      : STATUS_META[status].dotClass;

  const displayName = label ?? getAgentMeta(agent).label;
  const showFigure =
    showNumber &&
    (usageStyle === "numbers" || primaryLabel !== "--" || items.length === 0);

  const isActivelyWorking =
    status === "running" ||
    status === "waiting_approval" ||
    status === "waiting_input" ||
    hasActiveTools ||
    waitingCount > 0;
  const renderAsBot = Boolean(
    livingBots && (showBot !== undefined ? showBot || isActivelyWorking : true),
  );
  const innerLogo = renderAsBot ? (
    renderBot ? (
      renderBot({
        agent,
        mark: botMark,
        status,
        size: logoSize,
        activity,
        hasActiveTools,
      })
    ) : (
      <BotMark
        agent={agent}
        mark={botMark}
        status={status}
        size={logoSize}
        enabled
        reducedMotion={reducedMotion}
        activity={activity}
        hasActiveTools={hasActiveTools}
        theme={light ? "light" : "dark"}
      />
    )
  ) : (
    <AgentIcon agent={agent} size={logoSize} light={light} />
  );

  const body = (
    <>
      <span
        className="relative inline-grid shrink-0 place-items-center"
        style={{ width: size, height: size }}
      >
        {ringActive && (
          <MarkRing
            style={usageStyle}
            items={items}
            size={size}
            ringWidth={stroke}
            light={light}
            reduceMotion={reducedMotion}
          />
        )}
        <span className="relative z-10 inline-flex items-center justify-center">
          {innerLogo}
        </span>
        {showDot && (
          <span
            aria-hidden="true"
            className={`pointer-events-none absolute -right-0.5 -bottom-0.5 z-20 rounded-full ${dotClass}`}
            style={{
              width: Math.max(6, Math.round(size * 0.28)),
              height: Math.max(6, Math.round(size * 0.28)),
              boxShadow: `0 0 0 1.5px ${light ? "#f5f5f7" : "#0b0b0c"}`,
            }}
          />
        )}
        {waitingCount > 0 && (
          <span
            aria-hidden="true"
            className={`pointer-events-none absolute -top-1 -right-1 z-20 flex h-3.5 min-w-3.5 items-center justify-center rounded-full px-0.5 text-[8.5px] font-bold tabular-nums ${
              hasHighRisk ? "bg-rose-500 text-white" : "bg-amber-400 text-slate-950"
            }`}
          >
            {waitingCount}
          </span>
        )}
      </span>

      {usageStyle === "bars" && (
        <MarkBars
          items={items}
          size={size}
          ringWidth={stroke}
          light={light}
          reduceMotion={reducedMotion}
        />
      )}

      {showFigure && (
        <span
          className="hud-tabular whitespace-nowrap leading-none font-medium"
          style={{
            fontSize,
            color: numberColor,
          }}
        >
          {primaryLabel}
        </span>
      )}
    </>
  );

  const sharedStyle = {
    gap: labelGap,
    padding: focused ? "2px 5px" : "2px 3px",
    borderRadius: 9999,
    backgroundColor: focused
      ? light
        ? "rgba(0, 0, 0, 0.08)"
        : "rgba(255, 255, 255, 0.14)"
      : "transparent",
  };

  if (!interactive) {
    return (
      <span
        className="inline-flex shrink-0 items-center transition-colors duration-150"
        style={sharedStyle}
        title={title ?? `${displayName} · ${primaryLabel}`}
      >
        {body}
      </span>
    );
  }

  return (
    <button
      type="button"
      onClick={onClick}
      onPointerDown={onPointerDown}
      onPointerEnter={() => onHover?.(agent)}
      onPointerLeave={() => onHover?.(null)}
      tabIndex={-1}
      onFocus={(e) => e.currentTarget.blur()}
      title={title ?? `${displayName} · ${primaryLabel}`}
      aria-label={`${displayName} ${primaryLabel}`}
      className="inline-flex shrink-0 cursor-pointer items-center border-0 transition-all duration-150 hover:opacity-95"
      style={sharedStyle}
    >
      {body}
    </button>
  );
}
