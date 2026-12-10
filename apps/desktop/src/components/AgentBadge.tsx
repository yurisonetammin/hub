import type { AgentKind, SessionSource, SessionStatus } from "../types";
import {
  AGENT_META,
  ALL_AGENTS,
  WEB_SIGN_IN_AGENTS,
  getAgentMeta,
  accountProviderLabel,
  type AgentMeta,
} from "./agentMeta";
import {
  AGENT_ICON_MAP,
  SETTINGS_WALLPAPER_URL,
  getAgentIcon,
  hasAgentIcon,
  type AgentIconSpec,
} from "./agentIcons";

export {
  AGENT_ICON_MAP,
  AGENT_META,
  ALL_AGENTS,
  SETTINGS_WALLPAPER_URL,
  WEB_SIGN_IN_AGENTS,
  getAgentIcon,
  getAgentMeta,
  accountProviderLabel,
  hasAgentIcon,
};
export type { AgentIconSpec, AgentMeta };

export const STATUS_META: Record<
  SessionStatus,
  { label: string; dotClass: string; glowColor: string; pillClass: string }
> = {
  waiting_approval: {
    label: "待审批",
    dotClass: "bg-amber-400 hud-glow-pulse",
    glowColor: "#f59e0b",
    pillClass: "bg-amber-500/15 text-amber-300 border-amber-400/30",
  },
  waiting_input: {
    label: "待确认",
    dotClass: "bg-violet-400",
    glowColor: "#a78bfa",
    pillClass: "bg-violet-500/15 text-violet-300 border-violet-400/30",
  },
  running: {
    label: "运行中",
    dotClass: "bg-sky-400 hud-glow-pulse",
    glowColor: "#38bdf8",
    pillClass: "bg-sky-500/15 text-sky-300 border-sky-400/30",
  },
  error: {
    label: "异常",
    dotClass: "bg-rose-400",
    glowColor: "#fb7185",
    pillClass: "bg-rose-500/15 text-rose-300 border-rose-400/30",
  },
  done: {
    label: "已完成",
    dotClass: "bg-emerald-400",
    glowColor: "#34d399",
    pillClass: "bg-emerald-500/15 text-emerald-300 border-emerald-400/30",
  },
  idle: {
    label: "空闲",
    dotClass: "bg-slate-500",
    glowColor: "#64748b",
    pillClass: "bg-slate-500/15 text-slate-300 border-slate-400/20",
  },
};

export const SOURCE_LABEL: Record<SessionSource, string> = {
  hook: "Hook",
  log_watcher: "Log",
  process: "Proc",
  simulated: "Sim",
};

function FallbackAgentSvg({
  agent,
  size,
  className,
}: {
  agent: AgentKind;
  size: number;
  className?: string;
}) {
  const s = {
    width: size,
    height: size,
    viewBox: "0 0 24 24",
    fill: "none",
    className,
    style: { flexShrink: 0 as const },
  };

  if (agent === "gemini_cli") {
    return (
      <svg {...s} aria-hidden="true">
        <path
          d="M12 3C13.2 8.2 15.8 10.8 21 12C15.8 13.2 13.2 15.8 12 21C10.8 15.8 8.2 13.2 3 12C8.2 10.8 10.8 8.2 12 3Z"
          stroke="currentColor"
          strokeWidth="1.8"
          strokeLinejoin="round"
        />
      </svg>
    );
  }

  // droid or any future agent without a bundled PNG mark
  return (
    <svg {...s} aria-hidden="true">
      <circle cx="12" cy="12" r="3.2" stroke="currentColor" strokeWidth="1.8" />
      <path
        d="M12 3.5V6.5M12 17.5V20.5M3.5 12H6.5M17.5 12H20.5M6 6L8.2 8.2M15.8 15.8L18 18M18 6L15.8 8.2M8.2 15.8L6 18"
        stroke="currentColor"
        strokeWidth="1.7"
        strokeLinecap="round"
      />
    </svg>
  );
}

export function AgentIcon({
  agent,
  size = 16,
  light,
  className,
}: {
  agent: AgentKind;
  size?: number;
  light?: boolean;
  className?: string;
}) {
  const icon = getAgentIcon(agent, light);
  const label = getAgentMeta(agent).label;

  if (!icon) {
    return <FallbackAgentSvg agent={agent} size={size} className={className} />;
  }

  if (icon.tint) {
    return (
      <span
        role="img"
        aria-label={label}
        className={className}
        style={{
          display: "inline-block",
          flexShrink: 0,
          width: size,
          height: size,
          backgroundColor: icon.tint,
          maskImage: `url("${icon.url}")`,
          WebkitMaskImage: `url("${icon.url}")`,
          maskPosition: "center",
          maskRepeat: "no-repeat",
          maskSize: "contain",
        }}
      />
    );
  }

  const radius = size >= 20 ? 4 : size >= 14 ? 3 : 2;
  return (
    <img
      src={icon.url}
      alt={label}
      width={size}
      height={size}
      draggable={false}
      className={className}
      style={{
        width: size,
        height: size,
        objectFit: "contain",
        borderRadius: radius,
        flexShrink: 0,
        display: "inline-block",
      }}
    />
  );
}
