import { useMemo } from "react";
import { useI18n } from "../../../i18n";
import type { TurnInfo } from "../../../types";
import { fmtCompactTok } from "./sessionHelpers";

interface Props {
  turns: TurnInfo[];
  contextWindow: number;
}

export function ContextChart({ turns, contextWindow }: Props) {
  const { t } = useI18n();
  const W = 680;
  const H = 126;
  const PAD_L = 8;
  const PAD_R = 42;
  const PAD_T = 16;
  const PAD_B = 14;
  const plotW = W - PAD_L - PAD_R;
  const plotH = H - PAD_T - PAD_B;

  const peakUsed = Math.max(1, ...turns.map((tu) => tu.context_used));
  const limit = contextWindow > 0 ? contextWindow : Math.ceil(peakUsed * 1.1);

  // Split turns into contiguous segments broken whenever a turn compacted.
  const segments = useMemo(() => {
    const groups: Array<Array<{ idx: number; turn: TurnInfo }>> = [];
    let current: Array<{ idx: number; turn: TurnInfo }> = [];
    turns.forEach((turn, idx) => {
      current.push({ idx, turn });
      if (turn.compacted && idx < turns.length - 1) {
        groups.push(current);
        current = [];
      }
    });
    if (current.length > 0) groups.push(current);
    return groups;
  }, [turns]);

  const xAt = (idx: number) =>
    turns.length <= 1
      ? PAD_L + plotW / 2
      : PAD_L + (idx / (turns.length - 1)) * plotW;
  const yAt = (used: number) =>
    PAD_T + plotH - (Math.min(used, limit) / Math.max(1, limit)) * plotH;

  const last = turns.at(-1);
  const lastPct = limit > 0 && last ? Math.round((last.context_used / limit) * 100) : 0;

  return (
    <div
      className="rounded-xl border p-3.5 space-y-2"
      style={{
        backgroundColor: "var(--hud-card)",
        borderColor: "var(--hud-card-border)",
      }}
    >
      <div className="flex items-baseline justify-between gap-2">
        <span className="text-[13px] font-semibold" style={{ color: "var(--hud-text)" }}>
          {t("sessions.context_window_title")}
        </span>
        <span className="hud-tabular text-[10.5px]" style={{ color: "var(--hud-text-muted)" }}>
          {t("sessions.context_window_sub", { limit: fmtCompactTok(limit) })}
        </span>
      </div>

      {turns.length > 0 ? (
        <svg viewBox={`0 0 ${W} ${H}`} className="w-full overflow-visible">
          {/* Limit dashed line */}
          <line
            x1={PAD_L}
            y1={PAD_T}
            x2={W - PAD_R}
            y2={PAD_T}
            stroke="#f59e0b"
            strokeOpacity={0.55}
            strokeDasharray="3 3"
          />
          <text
            x={PAD_L + 4}
            y={PAD_T + 10}
            fontSize="9.5"
            fill="#f59e0b"
            opacity={0.9}
          >
            {t("sessions.context_cap", { limit: fmtCompactTok(limit) })}
          </text>

          {[0, 0.5, 1].map((frac) => {
            const y = PAD_T + plotH * (1 - frac);
            return (
              <g key={frac}>
                <line
                  x1={PAD_L}
                  y1={y}
                  x2={W - PAD_R}
                  y2={y}
                  stroke="rgba(255,255,255,0.07)"
                />
                <text
                  x={W - PAD_R + 6}
                  y={y + 3}
                  fontSize="9.5"
                  fill="rgba(255,255,255,0.45)"
                >
                  {fmtCompactTok(limit * frac)}
                </text>
              </g>
            );
          })}

          {segments.map((seg, sIdx) => {
            const pts = seg.map((p) => `${xAt(p.idx).toFixed(1)},${yAt(p.turn.context_used).toFixed(1)}`);
            const lineD = `M ${pts.join(" L ")}`;
            const firstX = xAt(seg[0].idx).toFixed(1);
            const lastX = xAt(seg[seg.length - 1].idx).toFixed(1);
            const baseY = (PAD_T + plotH).toFixed(1);
            const areaD = `${lineD} L ${lastX},${baseY} L ${firstX},${baseY} Z`;
            const compactX =
              seg[seg.length - 1].turn.compacted && sIdx < segments.length - 1
                ? xAt(seg[seg.length - 1].idx) + 6
                : null;
            return (
              <g key={sIdx}>
                <path d={areaD} fill="#32d583" fillOpacity={0.22} />
                <path
                  d={lineD}
                  fill="none"
                  stroke="#32d583"
                  strokeWidth={1.75}
                  strokeLinejoin="round"
                />
                {compactX != null && (
                  <g>
                    <line
                      x1={compactX}
                      y1={PAD_T}
                      x2={compactX}
                      y2={PAD_T + plotH}
                      stroke="#f59e0b"
                      strokeOpacity={0.75}
                      strokeDasharray="3 3"
                    />
                    <text
                      x={compactX + 3}
                      y={PAD_T + plotH - 4}
                      fontSize="9"
                      fill="#f59e0b"
                    >
                      {t("sessions.compacted")}
                    </text>
                  </g>
                )}
              </g>
            );
          })}

          {last && (
            <g>
              <circle
                cx={xAt(turns.length - 1)}
                cy={yAt(last.context_used)}
                r={3}
                fill="#32d583"
              />
              <text
                x={Math.min(W - PAD_R - 4, xAt(turns.length - 1))}
                y={Math.max(PAD_T + 10, yAt(last.context_used) - 8)}
                textAnchor="end"
                fontSize="10"
                fontWeight="600"
                fill="#32d583"
              >
                {fmtCompactTok(last.context_used)} · {lastPct}%
              </text>
            </g>
          )}
        </svg>
      ) : (
        <div className="py-5 text-center text-[11.5px]" style={{ color: "var(--hud-text-muted)" }}>
          {t("ledger.detail_empty")}
        </div>
      )}
    </div>
  );
}
