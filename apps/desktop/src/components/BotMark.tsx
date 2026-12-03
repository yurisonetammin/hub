import { useEffect, useMemo, useRef, useState } from "react";
import type { AgentKind, SessionStatus } from "../types";
import { AgentIcon, getAgentMeta } from "./AgentBadge";
import {
  BotActor,
  clock,
  cueForStatusTransition,
  getAgentArtwork,
  loadClawd,
  makeForm,
  mapSessionToBotState,
  paintMark,
  releaseCanvas,
  type ClawdSheet,
  type PointerPosition,
} from "../bots";

export { mapSessionToBotState };

export interface BotMarkProps {
  agent: AgentKind;
  status: SessionStatus;
  size?: number;
  enabled?: boolean;
  reducedMotion?: boolean;
  activity?: string;
  hasActiveTools?: boolean;
  accentColor?: string;
  theme?: "dark" | "light";
  className?: string;
  pointer?: PointerPosition | null;
  subagents?: boolean;
  outline?: number;
  mark?: string;
}

/**
 * Living Bot mark: renders Anthropic's Clawd pixel sprite sheet for `claude_code`
 * and DPR-aware procedural living robots for all other agents, with real-time
 * cursor eye tracking, 24/12/6 fps tiered throttling, and static `<AgentIcon />`
 * fallback when `enabled === false`.
 */
export function BotMark({
  agent,
  status,
  size = 24,
  enabled = true,
  reducedMotion = false,
  activity,
  hasActiveTools = false,
  accentColor,
  theme = "dark",
  className = "",
  pointer = null,
  subagents = false,
  outline = 0,
  mark,
}: BotMarkProps) {
  const light = theme === "light";
  const isClaude = agent === "claude_code";
  const containerRef = useRef<HTMLSpanElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const wakeRef = useRef<((aimOnly?: boolean) => void) | null>(null);
  const sheetRef = useRef<ClawdSheet | null>(null);
  const hoveredRef = useRef(false);
  const prevStatusRef = useRef<SessionStatus>(status);
  const [hovered, setHovered] = useState(false);
  const [ready, setReady] = useState(false);

  const semanticState = useMemo(
    () =>
      mapSessionToBotState({
        status,
        activity,
        hasActiveTools,
        subagents,
        hovered,
      }),
    [status, activity, hasActiveTools, subagents, hovered],
  );

  const propsRef = useRef({
    size,
    enabled,
    reducedMotion,
    pointer,
    outline,
  });
  propsRef.current = { size, enabled, reducedMotion, pointer, outline };

  const actor = useMemo(
    () =>
      new BotActor(semanticState, clock(), {
        staysBot: true,
        awake: true,
      }),
    [agent],
  );

  useEffect(() => {
    const now = clock();
    const changed = actor.set(semanticState, now);
    const cue = cueForStatusTransition(prevStatusRef.current, status, now);
    prevStatusRef.current = status;
    const played = actor.playCue(cue, now);
    if (changed || played) wakeRef.current?.();
  }, [
    actor,
    status,
    semanticState.look,
    semanticState.subagents,
    semanticState.badge,
    semanticState.hovered,
    semanticState.holds,
    semanticState.card,
    semanticState.facing,
  ]);

  useEffect(() => {
    actor.invalidate();
    wakeRef.current?.();
  }, [actor, size, enabled, reducedMotion, outline]);

  useEffect(() => {
    wakeRef.current?.(true);
  }, [pointer?.x, pointer?.y]);

  useEffect(() => {
    if (!enabled) return;
    setReady(false);
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;

    const artwork = getAgentArtwork(agent, light, accentColor);
    const form = makeForm(agent, artwork, light, accentColor, mark);
    actor.fit(form);

    let disposed = false;
    const painter = paintMark(canvas, ctx, {
      container: containerRef.current,
      actor,
      isClaude,
      light,
      form,
      getSheet: () => sheetRef.current,
      props: propsRef,
      onReady: () => {
        if (!disposed) setReady(true);
      },
    });
    wakeRef.current = painter.wake;

    if (isClaude) {
      if (sheetRef.current) {
        actor.clawd.useSheet(sheetRef.current);
        painter.wake();
      } else {
        void loadClawd()
          .then((sheet) => {
            if (disposed) return;
            sheetRef.current = sheet;
            actor.clawd.useSheet(sheet);
            actor.invalidate();
            painter.wake();
          })
          .catch(() => {
            // Procedural Clawd remains active if sprite sheet fails to load.
          });
      }
    }

    return () => {
      disposed = true;
      painter.dispose();
      wakeRef.current = null;
      releaseCanvas(canvas);
    };
  }, [actor, agent, isClaude, light, accentColor, enabled, mark]);

  const meta = getAgentMeta(agent);
  const iconSize = Math.max(12, Math.round(size * 0.72));

  if (!enabled) {
    return (
      <span
        role="img"
        aria-label={`${meta.label}: ${status}`}
        data-bot-agent={agent}
        data-bot-enabled="false"
        className={`inline-flex shrink-0 items-center justify-center ${className}`}
        style={{ width: size, height: size }}
      >
        <AgentIcon agent={agent} size={iconSize} />
      </span>
    );
  }

  return (
    <span
      ref={containerRef}
      role="img"
      aria-label={`${meta.label}: ${semanticState.look}`}
      data-bot-agent={agent}
      data-bot-state={semanticState.look}
      data-bot-enabled="true"
      className={`relative inline-flex shrink-0 items-center justify-center overflow-visible select-none ${className}`}
      style={{ width: size, height: size }}
      onPointerEnter={() => {
        if (!hoveredRef.current) {
          hoveredRef.current = true;
          setHovered(true);
        }
      }}
      onPointerLeave={() => {
        if (hoveredRef.current) {
          hoveredRef.current = false;
          setHovered(false);
        }
      }}
    >
      {!ready && <AgentIcon agent={agent} size={iconSize} />}
      <canvas
        ref={canvasRef}
        aria-hidden="true"
        style={{
          position: "absolute",
          visibility: ready ? undefined : "hidden",
          pointerEvents: "none",
        }}
      />
    </span>
  );
}

const SHOWCASE_AGENTS: readonly AgentKind[] = [
  "claude_code",
  "codex",
  "antigravity",
  "cursor",
  "gemini_cli",
  "deepseek",
  "workbuddy",
  "openclaw",
];

const SHOWCASE_STATUSES: readonly { status: SessionStatus; label: string; activity?: string }[] = [
  { status: "idle", label: "Idle" },
  { status: "running", label: "Thinking" },
  { status: "running", label: "Tool", activity: "edit file" },
  { status: "waiting_approval", label: "Waiting" },
  { status: "done", label: "Done" },
  { status: "error", label: "Alert" },
];

export interface BotShowcaseProps {
  enabled?: boolean;
  reducedMotion?: boolean;
  theme?: "dark" | "light";
  size?: number;
  className?: string;
}

/** Interactive Living Bots preview strip suitable for Settings panels. */
export function BotShowcase({
  enabled = true,
  reducedMotion = false,
  theme = "dark",
  size = 28,
  className = "",
}: BotShowcaseProps) {
  const [selected, setSelected] = useState(0);
  const current = SHOWCASE_STATUSES[selected] ?? SHOWCASE_STATUSES[0];
  return (
    <div className={`flex flex-col gap-2.5 ${className}`}>
      <div className="flex flex-wrap items-center gap-1.5">
        {SHOWCASE_STATUSES.map((item, idx) => (
          <button
            key={item.label}
            type="button"
            onClick={() => setSelected(idx)}
            className={`rounded-md px-2 py-0.5 text-[11px] font-medium transition ${
              idx === selected
                ? "bg-sky-500/20 text-sky-300 ring-1 ring-sky-400/40"
                : "bg-slate-500/10 text-slate-400 hover:bg-slate-500/20"
            }`}
          >
            {item.label}
          </button>
        ))}
      </div>
      <div className="grid grid-cols-4 gap-2 sm:grid-cols-8">
        {SHOWCASE_AGENTS.map((agent) => {
          const meta = getAgentMeta(agent);
          return (
            <div
              key={agent}
              title={meta.label}
              className="flex flex-col items-center gap-1 rounded-lg border border-slate-500/20 bg-slate-500/5 px-1.5 py-2"
            >
              <BotMark
                agent={agent}
                status={current.status}
                activity={current.activity}
                hasActiveTools={Boolean(current.activity)}
                size={size}
                enabled={enabled}
                reducedMotion={reducedMotion}
                theme={theme}
              />
              <span className="max-w-full truncate text-[10px] opacity-75">
                {meta.short}
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
