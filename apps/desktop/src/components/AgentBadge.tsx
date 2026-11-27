import type { AgentKind, SessionSource, SessionStatus } from "../types";
import { AGENT_META, ALL_AGENTS, getAgentMeta, type AgentMeta } from "./agentMeta";

export { AGENT_META, ALL_AGENTS, getAgentMeta };
export type { AgentMeta };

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

export function AgentIcon({
  agent,
  size = 16,
}: {
  agent: AgentKind;
  size?: number;
}) {
  const s = { width: size, height: size, viewBox: "0 0 24 24", fill: "none" };

  if (agent === "codex") {
    return (
      <svg {...s}>
        <rect x="3" y="4" width="18" height="16" rx="4" stroke="currentColor" strokeWidth="1.8" />
        <path d="M8 9.5L11 12L8 14.5M12.5 14.5H16" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    );
  }
  if (agent === "antigravity") {
    return (
      <svg {...s}>
        <path d="M12 3L19.5 18.5L12 14.8L4.5 18.5L12 3Z" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
        <circle cx="12" cy="11.2" r="1.5" fill="currentColor" />
      </svg>
    );
  }
  if (agent === "claude_code") {
    return (
      <svg {...s}>
        <path d="M12 3V21M4.2 7.5L19.8 16.5M19.8 7.5L4.2 16.5" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" />
      </svg>
    );
  }
  if (agent === "cursor") {
    return (
      <svg {...s}>
        <path d="M12 3L20 7.5V16.5L12 21L4 16.5V7.5L12 3Z" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
        <path d="M12 12L20 7.5M12 12V21M12 12L4 7.5" stroke="currentColor" strokeWidth="1.5" />
      </svg>
    );
  }
  if (agent === "gemini_cli") {
    return (
      <svg {...s}>
        <path d="M12 3C13.2 8.2 15.8 10.8 21 12C15.8 13.2 13.2 15.8 12 21C10.8 15.8 8.2 13.2 3 12C8.2 10.8 10.8 8.2 12 3Z" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
      </svg>
    );
  }
  if (agent === "opencode" || agent === "kilo" || agent === "mimo_code" || agent === "teleagent") {
    return (
      <svg {...s}>
        <path d="M8.5 7.5L4 12L8.5 16.5M15.5 7.5L20 12L15.5 16.5M13.5 6L10.5 18" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    );
  }
  if (agent === "workbuddy" || agent === "codebuddy" || agent === "codebuddy_cn") {
    return (
      <svg {...s}>
        <rect x="4" y="6" width="16" height="13" rx="4" stroke="currentColor" strokeWidth="1.8" />
        <path d="M9 6V4.5M15 6V4.5M9 12H9.01M15 12H15.01M9.5 15.5C10.5 16.3 13.5 16.3 14.5 15.5" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
      </svg>
    );
  }
  if (agent === "deepseek") {
    return (
      <svg {...s}>
        <path d="M4 13.5C6 8.5 11.5 6.5 16.5 9.5C18.5 10.7 19.5 12.2 20 14C17.5 16.5 13 18 8.5 17C6.2 16.5 4.8 15.2 4 13.5Z" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
        <circle cx="14.5" cy="12" r="1.2" fill="currentColor" />
      </svg>
    );
  }
  if (agent === "grok_cli" || agent === "grok_bot") {
    return (
      <svg {...s}>
        <circle cx="12" cy="12" r="7.5" stroke="currentColor" strokeWidth="1.8" />
        <path d="M6.5 17.5L17.5 6.5" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
      </svg>
    );
  }
  if (agent === "copilot") {
    return (
      <svg {...s}>
        <rect x="3.5" y="7" width="17" height="11" rx="5.5" stroke="currentColor" strokeWidth="1.8" />
        <circle cx="9.2" cy="12.5" r="1.6" fill="currentColor" />
        <circle cx="14.8" cy="12.5" r="1.6" fill="currentColor" />
      </svg>
    );
  }
  if (agent === "kimi") {
    return (
      <svg {...s}>
        <path d="M16.8 15.6A7.5 7.5 0 0 1 8.4 7.2A7.5 7.5 0 1 0 16.8 15.6Z" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
      </svg>
    );
  }
  if (agent === "qwen" || agent === "qoder" || agent === "qoder_cn" || agent === "qoder_work") {
    return (
      <svg {...s}>
        <circle cx="11.5" cy="11.5" r="6.8" stroke="currentColor" strokeWidth="1.8" />
        <path d="M15.8 15.8L20 20" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
      </svg>
    );
  }
  if (agent === "trae" || agent === "trae_cn" || agent === "ark") {
    return (
      <svg {...s}>
        <path d="M5 6.5H19M12 6.5V19M7.5 11.5L12 19L16.5 11.5" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    );
  }
  if (agent === "glm" || agent === "zcode") {
    return (
      <svg {...s}>
        <path d="M6 6.5H18L6 17.5H18" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    );
  }
  if (agent === "minimax" || agent === "minimax_code") {
    return (
      <svg {...s}>
        <path d="M4.5 17V7L9.5 13L14.5 7L19.5 17" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    );
  }
  if (agent === "pi" || agent === "oh_my_pi") {
    return (
      <svg {...s}>
        <path d="M5 7.5H19M9 7.5V17.5M15 7.5V15.5C15 16.8 16 17.5 17.5 17.5" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    );
  }
  if (agent === "devin") {
    return (
      <svg {...s}>
        <path d="M12 3.5L20.5 12L12 20.5L3.5 12L12 3.5Z" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
        <circle cx="12" cy="12" r="2.2" fill="currentColor" />
      </svg>
    );
  }
  if (agent === "openclaw" || agent === "hermes" || agent === "goose") {
    return (
      <svg {...s}>
        <path d="M5 17C7 10 12 6.5 19.5 5.5C18 11.5 15 16 8.5 18.5L5 17Z" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
        <path d="M9.5 14L15 9.5" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
      </svg>
    );
  }
  // droid, cline, roo_code
  return (
    <svg {...s}>
      <circle cx="12" cy="12" r="3.2" stroke="currentColor" strokeWidth="1.8" />
      <path d="M12 3.5V6.5M12 17.5V20.5M3.5 12H6.5M17.5 12H20.5M6 6L8.2 8.2M15.8 15.8L18 18M18 6L15.8 8.2M8.2 15.8L6 18" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
    </svg>
  );
}
