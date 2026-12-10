import { useEffect, useMemo, useRef, useState } from "react";
import type { ResolvedAppearance } from "../../../appearance";
import { SETTINGS_WALLPAPER_URL } from "../../../components/agentIcons";
import {
  AgentUsageMark,
  collectRestingAgents,
  displayQuotaPct,
  levelFillColor,
  quotaLevelFromPct,
  type RestingAgentItem,
} from "../../../components/usage-meter/index";
import type { HudSnapshotEx } from "../../../screenTypes";
import type { AgentKind, HudMode, QuotaDisplay, UsageStyle } from "../../../types";
import { resolveDockOpacity, useDockOpacity } from "./dockOpacity";

interface SampleSeed {
  agent: AgentKind;
  label: string;
  usedPcts: number[];
  status: "running" | "idle";
}

const SAMPLE_SEEDS: readonly SampleSeed[] = [
  { agent: "codex", label: "Codex", usedPcts: [38, 62], status: "running" },
  { agent: "claude_code", label: "Claude Code", usedPcts: [74, 48], status: "idle" },
  { agent: "antigravity", label: "Antigravity", usedPcts: [22], status: "idle" },
  { agent: "cursor", label: "Cursor", usedPcts: [91, 55], status: "idle" },
];

function buildSampleAgents(
  light: boolean,
  quotaDisplay: QuotaDisplay,
  shortestFirst: boolean,
  warnPct: number,
  dangerPct: number,
  order: string[],
): RestingAgentItem[] {
  const rank = (agent: AgentKind) => {
    const idx = order.indexOf(agent);
    return idx >= 0 ? idx : order.length;
  };
  return [...SAMPLE_SEEDS]
    .sort((a, b) => rank(a.agent) - rank(b.agent))
    .map((seed) => {
      const items = seed.usedPcts.map((used) => ({
        percent: displayQuotaPct(used, quotaDisplay),
        color: levelFillColor(quotaLevelFromPct(used, warnPct, dangerPct), light),
      }));
      const pickedUsed = shortestFirst ? seed.usedPcts[0] : Math.max(...seed.usedPcts);
      const shownPct = displayQuotaPct(pickedUsed, quotaDisplay) ?? 0;
      const level = quotaLevelFromPct(Math.max(...seed.usedPcts), warnPct, dangerPct);
      return {
        agent: seed.agent,
        label: seed.label,
        status: seed.status,
        working: seed.status === "running" ? 1 : 0,
        waiting: 0,
        hasHighRisk: false,
        activeTools: false,
        level,
        items,
        primaryLabel: `${Math.round(shownPct)}%`,
        hasQuota: true,
        balanceLabel: null,
        recentTokenLabel: null,
        accounts: [],
        sessions: [],
      };
    });
}

function notchIslandPath(width: number, height: number, ear = 8, radius = 12): string {
  const w = Math.max(width, ear * 2 + radius * 2);
  const h = Math.max(height, radius + 4);
  const r = Math.min(radius, h - 2);
  return [
    `M 0 0`,
    `Q ${ear} 0 ${ear} ${ear}`,
    `L ${ear} ${h - r}`,
    `Q ${ear} ${h} ${ear + r} ${h}`,
    `L ${w - ear - r} ${h}`,
    `Q ${w - ear} ${h} ${w - ear} ${h - r}`,
    `L ${w - ear} ${ear}`,
    `Q ${w - ear} 0 ${w} 0`,
    `Z`,
  ].join(" ");
}

export function SmallHUDPreview({
  snapshot,
  resolvedAppearance,
}: {
  snapshot: HudSnapshotEx;
  resolvedAppearance: ResolvedAppearance;
}) {
  const cfg = snapshot.config;
  const hudMode: HudMode = cfg.hud_mode ?? "simple";
  const usageStyle: UsageStyle = cfg.usage_style ?? "segments";
  const markSize = cfg.mark_size ?? 22;
  const logoSpacing = cfg.logo_spacing ?? 10;
  const ringWidth = cfg.ring_width ?? 1.5;
  const greyNumbers = cfg.grey_numbers ?? false;
  const greyNumberOpacity = cfg.grey_number_opacity ?? 0.65;
  const shortestFirst = cfg.shortest_window_first ?? false;
  const quotaDisplay: QuotaDisplay = cfg.quota_display ?? "used";
  const livingBots = cfg.living_bots ?? false;
  const reducedMotion = cfg.motion_level === "reduced";
  const [dockOpacity] = useDockOpacity();
  const opacity = Math.max(
    0.45,
    Math.min(1, resolveDockOpacity(dockOpacity, cfg.surface_opacity ?? 0.92)),
  );

  const light =
    cfg.appearance === "light" ||
    (cfg.appearance === "system" && resolvedAppearance === "light");

  const agents = useMemo(() => {
    const live = collectRestingAgents(snapshot, { light });
    const hasRichData = live.some(
      (item) => item.hasQuota || item.balanceLabel != null || item.recentTokenLabel != null,
    );
    if (hasRichData && live.length > 0) return live.slice(0, 6);
    return buildSampleAgents(
      light,
      quotaDisplay,
      shortestFirst,
      cfg.glow_warn_pct ?? 70,
      cfg.glow_danger_pct ?? 90,
      cfg.agent_order ?? [],
    );
  }, [
    snapshot,
    light,
    quotaDisplay,
    shortestFirst,
    cfg.glow_warn_pct,
    cfg.glow_danger_pct,
    cfg.agent_order,
  ]);

  const stageRef = useRef<HTMLDivElement>(null);
  const stripRef = useRef<HTMLDivElement>(null);
  const [scale, setScale] = useState(1);
  const [stripDims, setStripDims] = useState({ width: 220, height: 36 });

  useEffect(() => {
    const stageEl = stageRef.current;
    const stripEl = stripRef.current;
    if (!stageEl || !stripEl) return;

    const recalc = () => {
      const stageW = stageEl.clientWidth;
      const stripW = stripEl.offsetWidth;
      const stripH = stripEl.offsetHeight;
      setStripDims((prev) =>
        prev.width === stripW && prev.height === stripH
          ? prev
          : { width: stripW, height: stripH },
      );
      const margin = hudMode === "simple" ? 28 : 20;
      const avail = Math.max(120, stageW - margin * 2);
      const nextScale = stripW > avail ? Math.max(0.42, avail / stripW) : 1;
      setScale(nextScale);
    };

    recalc();
    const ro = new ResizeObserver(recalc);
    ro.observe(stageEl);
    ro.observe(stripEl);
    return () => ro.disconnect();
  }, [hudMode, agents.length, markSize, logoSpacing, usageStyle, ringWidth, greyNumbers]);

  const isNotch = hudMode === "notch";
  const stripSurface = light
    ? `rgba(245, 245, 247, ${opacity})`
    : `rgba(11, 11, 12, ${opacity})`;
  const stripBorder = light
    ? "rgba(0, 0, 0, 0.10)"
    : "rgba(255, 255, 255, 0.14)";

  return (
    <div className="px-3.5 py-3">
      <div
        ref={stageRef}
        aria-hidden="true"
        className="relative h-[116px] w-full overflow-hidden rounded-[9px] select-none pointer-events-none"
        style={{
          backgroundImage: `url("${SETTINGS_WALLPAPER_URL}")`,
          backgroundSize: "cover",
          backgroundPosition: "center",
          boxShadow: "inset 0 0 0 1px rgba(255, 255, 255, 0.08)",
        }}
      >
        <div
          style={{
            position: "absolute",
            left: "50%",
            top: isNotch ? 0 : 12,
            transform: `translateX(-50%) scale(${scale})`,
            transformOrigin: "top center",
          }}
        >
          <div className="relative inline-flex items-center justify-center">
            {isNotch && (
              <svg
                width={stripDims.width + 16}
                height={stripDims.height}
                className="pointer-events-none absolute top-0"
                style={{ left: -8, overflow: "visible" }}
              >
                <path
                  d={notchIslandPath(stripDims.width + 16, stripDims.height, 8, 12)}
                  fill={stripSurface}
                  stroke={stripBorder}
                  strokeWidth="0.75"
                />
              </svg>
            )}

            <div
              ref={stripRef}
              className="relative z-10 inline-flex items-center"
              style={{
                gap: logoSpacing,
                padding: isNotch ? "7px 14px 8px" : "6px 12px",
                borderRadius: isNotch ? "0 0 12px 12px" : 9999,
                background: isNotch ? "transparent" : stripSurface,
                border: isNotch ? "none" : `1px solid ${stripBorder}`,
                boxShadow: isNotch
                  ? undefined
                  : `0 6px 20px rgba(0, 0, 0, ${0.26 * opacity})`,
              }}
            >
              {agents.map((item) => (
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
                  markSize={markSize}
                  ringWidth={ringWidth}
                  greyNumbers={greyNumbers}
                  greyNumberOpacity={greyNumberOpacity}
                  light={light}
                  livingBots={livingBots}
                  reducedMotion={reducedMotion}
                  showNumber={usageStyle === "numbers"}
                  interactive={false}
                />
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
