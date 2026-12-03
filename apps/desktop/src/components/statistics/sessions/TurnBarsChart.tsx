import { useMemo, useState } from "react";
import { ChevronDown, ChevronUp } from "lucide-react";
import { useI18n } from "../../../i18n";
import type { TurnInfo } from "../../../types";
import { fmtHM } from "../../ledger/common";
import { fmtMoney } from "../statsHelpers";
import { SESSION_COLORS, fmtCompactTok } from "./sessionHelpers";

interface Props {
  turns: TurnInfo[];
}

export function TurnBarsChart({ turns }: Props) {
  const { t } = useI18n();
  const [selectedTurnId, setSelectedTurnId] = useState<string | null>(null);
  const [hoveredIdx, setHoveredIdx] = useState<number | null>(null);

  const turnValues = useMemo(
    () =>
      turns.map((tu) => {
        const added = tu.tokens.input + tu.tokens.reasoning + tu.tokens.output + tu.tokens.cache_write;
        return added > 0 ? added : tu.total_tokens;
      }),
    [turns],
  );

  const peakVal = Math.max(1, ...turnValues);
  const yTop = Math.ceil((peakVal * 1.18) / 1000) * 1000;
  const peakIndexes = useMemo(() => {
    const ranked = turnValues
      .map((v, idx) => ({ v, idx }))
      .filter((x) => x.v > 0)
      .sort((a, b) => b.v - a.v)
      .slice(0, 3)
      .map((x) => x.idx);
    return new Set(ranked);
  }, [turnValues]);

  const W = 680;
  const H = 148;
  const PAD_L = 8;
  const PAD_R = 40;
  const PAD_T = 20;
  const PAD_B = 22;
  const plotW = W - PAD_L - PAD_R;
  const plotH = H - PAD_T - PAD_B;
  const step = plotW / Math.max(1, turns.length);
  const barW = Math.max(4, Math.min(20, step * 0.62));

  const selectedTurn = turns.find((tu) => tu.id === selectedTurnId) ?? null;

  const tickIndices = useMemo(() => {
    const n = turns.length;
    if (n <= 1) return [0];
    if (n <= 6) return turns.map((_, i) => i);
    const stepIdx = Math.max(1, Math.floor((n - 1) / 3));
    const set = new Set([0, stepIdx, Math.min(n - 1, stepIdx * 2), n - 1]);
    return [...set].sort((a, b) => a - b);
  }, [turns]);

  return (
    <div
      className="rounded-xl border p-3.5 space-y-2.5"
      style={{
        backgroundColor: "var(--hud-card)",
        borderColor: "var(--hud-card-border)",
      }}
    >
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <div className="space-y-1">
          <div className="text-[13px] font-semibold" style={{ color: "var(--hud-text)" }}>
            {t("sessions.col_turn_tokens")}
          </div>
          <div className="flex flex-wrap items-center gap-3 text-[10.5px]" style={{ color: "var(--hud-text-muted)" }}>
            <span className="inline-flex items-center gap-1">
              <span className="h-1.5 w-1.5 rounded-sm" style={{ backgroundColor: SESSION_COLORS.input }} />
              {t("stats.tok_input")}
            </span>
            <span className="inline-flex items-center gap-1">
              <span className="h-1.5 w-1.5 rounded-sm" style={{ backgroundColor: SESSION_COLORS.reasoning }} />
              {t("stats.tok_reasoning")}
            </span>
            <span className="inline-flex items-center gap-1">
              <span className="h-1.5 w-1.5 rounded-sm" style={{ backgroundColor: SESSION_COLORS.output }} />
              {t("stats.tok_output")}
            </span>
            <span className="inline-flex items-center gap-1 text-amber-400">
              ┆ {t("sessions.compacted")}
            </span>
          </div>
        </div>
        <span className="text-[10.5px]" style={{ color: "var(--hud-text-muted)" }}>
          {hoveredIdx != null && turns[hoveredIdx]
            ? `T${hoveredIdx + 1} · ${fmtCompactTok(turnValues[hoveredIdx])} · ${t("sessions.calls_count", { count: turns[hoveredIdx].calls })}`
            : t("sessions.turn_chart_hint")}
        </span>
      </div>

      {turns.length > 0 ? (
        <svg viewBox={`0 0 ${W} ${H}`} className="w-full overflow-visible">
          {[0, 0.5, 1].map((frac) => {
            const y = PAD_T + plotH * (1 - frac);
            const label = fmtCompactTok(yTop * frac);
            return (
              <g key={frac}>
                <line
                  x1={PAD_L}
                  y1={y}
                  x2={W - PAD_R}
                  y2={y}
                  stroke="rgba(255,255,255,0.08)"
                  strokeDasharray="2 3"
                />
                <text
                  x={W - PAD_R + 6}
                  y={y + 3}
                  fontSize="9.5"
                  fill="rgba(255,255,255,0.45)"
                >
                  {label}
                </text>
              </g>
            );
          })}

          {turns.map((tu, idx) => {
            const cx = PAD_L + idx * step + step / 2;
            const bx = cx - barW / 2;
            const totalAdded = Math.max(0, turnValues[idx]);
            const scale = totalAdded > 0 ? (totalAdded / yTop) * plotH : 0;
            const inPart = tu.tokens.input;
            const reasonPart = tu.tokens.reasoning;
            const outPart = tu.tokens.output + tu.tokens.cache_write;
            const denom = Math.max(1, inPart + reasonPart + outPart);
            const hIn = (inPart / denom) * scale;
            const hReason = (reasonPart / denom) * scale;
            const hOut = (outPart / denom) * scale;
            const base = PAD_T + plotH;
            const active = selectedTurnId === tu.id || hoveredIdx === idx;

            return (
              <g
                key={tu.id}
                className="cursor-pointer"
                onMouseEnter={() => setHoveredIdx(idx)}
                onMouseLeave={() => setHoveredIdx(null)}
                onClick={() =>
                  setSelectedTurnId((cur) => (cur === tu.id ? null : tu.id))
                }
              >
                {tu.compacted && (
                  <line
                    x1={cx + step * 0.45}
                    y1={PAD_T}
                    x2={cx + step * 0.45}
                    y2={base}
                    stroke="#f59e0b"
                    strokeOpacity={0.7}
                    strokeDasharray="3 3"
                  />
                )}
                <rect
                  x={cx - step / 2}
                  y={PAD_T}
                  width={step}
                  height={plotH}
                  fill="transparent"
                />
                {hIn > 0 && (
                  <rect
                    x={bx}
                    y={base - hIn}
                    width={barW}
                    height={hIn}
                    rx={1}
                    fill={SESSION_COLORS.input}
                    opacity={active ? 1 : 0.88}
                  />
                )}
                {hReason > 0 && (
                  <rect
                    x={bx}
                    y={base - hIn - hReason}
                    width={barW}
                    height={hReason}
                    fill={SESSION_COLORS.reasoning}
                  />
                )}
                {hOut > 0 && (
                  <rect
                    x={bx}
                    y={base - hIn - hReason - hOut}
                    width={barW}
                    height={hOut}
                    rx={1}
                    fill={SESSION_COLORS.output}
                  />
                )}
                {peakIndexes.has(idx) && (
                  <text
                    x={cx}
                    y={Math.max(10, base - scale - 4)}
                    textAnchor="middle"
                    fontSize="9.5"
                    fontWeight="600"
                    fill="var(--hud-text)"
                  >
                    {fmtCompactTok(totalAdded)}
                  </text>
                )}
              </g>
            );
          })}

          {tickIndices.map((idx) => (
            <text
              key={idx}
              x={PAD_L + idx * step + step / 2}
              y={H - 4}
              textAnchor="middle"
              fontSize="9.5"
              fill="rgba(255,255,255,0.45)"
            >
              T{idx + 1}
            </text>
          ))}
        </svg>
      ) : (
        <div className="py-6 text-center text-[11.5px]" style={{ color: "var(--hud-text-muted)" }}>
          {t("ledger.detail_empty")}
        </div>
      )}

      {selectedTurn && (
        <div
          className="rounded-lg border p-2.5 space-y-1.5"
          style={{
            backgroundColor: "var(--hud-surface-muted)",
            borderColor: "var(--hud-border-subtle)",
          }}
        >
          <div className="flex items-center justify-between text-[11px]">
            <span className="font-semibold" style={{ color: "var(--hud-text)" }}>
              T{turns.findIndex((x) => x.id === selectedTurn.id) + 1} · {fmtHM(selectedTurn.start_ms)} ·{" "}
              {t("sessions.calls_count", { count: selectedTurn.calls })}
            </span>
            <button
              type="button"
              onClick={() => setSelectedTurnId(null)}
              className="inline-flex cursor-pointer items-center gap-0.5 text-[10.5px]"
              style={{ color: "var(--hud-text-muted)" }}
            >
              {selectedTurn.calls_detail.length > 0 ? <ChevronUp className="h-3 w-3" /> : <ChevronDown className="h-3 w-3" />}
            </button>
          </div>
          <div className="max-h-36 space-y-1 overflow-y-auto hud-scroll">
            {selectedTurn.calls_detail.map((call, idx) => (
              <div
                key={idx}
                className="flex items-center justify-between gap-2 rounded px-1.5 py-1 text-[10.5px]"
                style={{ backgroundColor: "rgba(255,255,255,0.03)" }}
              >
                <span className="min-w-0 truncate" style={{ color: "var(--hud-text-secondary)" }}>
                  {fmtHM(call.at_ms)} · {call.model}
                  {call.tools && call.tools.length > 0 ? ` · ${call.tools.join(", ")}` : ""}
                </span>
                <span className="hud-tabular shrink-0" style={{ color: "var(--hud-text-muted)" }}>
                  {fmtCompactTok(call.total_tokens)}
                  {call.cost_usd > 0.001 ? ` · ${fmtMoney(call.cost_usd)}` : ""}
                </span>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
