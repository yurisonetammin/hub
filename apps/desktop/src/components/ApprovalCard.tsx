import { useEffect, useState } from "react";
import {
  Check,
  CheckCheck,
  Code2,
  CornerUpLeft,
  ShieldAlert,
  TriangleAlert,
  X,
} from "lucide-react";
import type { ApprovalDecision, ApprovalRequest } from "../types";
import { useI18n } from "../i18n";
import { ApprovalInputBlock } from "./statistics/ApprovalInputBlock";
import { AgentIcon, getAgentMeta } from "./AgentBadge";

interface Props {
  approval: ApprovalRequest;
  onResolve: (approvalId: string, decision: ApprovalDecision) => void;
}

const DENY_PRESET_KEYS = [
  "approval.preset_plan",
  "approval.preset_readonly",
  "approval.preset_no_touch",
];

export function ApprovalCard({ approval, onResolve }: Props) {
  const { t } = useI18n();
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [showRaw, setShowRaw] = useState(false);
  const [denying, setDenying] = useState(false);
  const [denyReason, setDenyReason] = useState("");
  const hasDeadline = approval.expires_at_ms > 0;

  useEffect(() => {
    if (!hasDeadline) return;
    const timer = window.setInterval(() => setNowMs(Date.now()), 200);
    return () => window.clearInterval(timer);
  }, [hasDeadline]);

  const totalMs = Math.max(1000, approval.expires_at_ms - approval.created_at_ms);
  const remainingMs = Math.max(0, approval.expires_at_ms - nowMs);
  const pct = Math.max(0, Math.min(100, (remainingMs / totalMs) * 100));
  const remainSecs = Math.ceil(remainingMs / 1000);
  const meta = getAgentMeta(approval.agent);
  const isHighRisk = approval.risk_level === "high";
  const sessionOnly = approval.allows_session_rule === true && approval.tool_name === "computer_use_app";

  const submitDeny = (reasonText?: string) => {
    const finalReason = (reasonText ?? denyReason).trim();
    onResolve(approval.id, {
      kind: "deny",
      reason: finalReason || t("approval.deny_default"),
    });
  };

  return (
    <div
      data-tone={isHighRisk ? "red" : "amber"}
      className={`hud-native-tool rounded-xl border p-3 shadow-lg shadow-black/40 ${
        isHighRisk
          ? "border-rose-500/60 bg-gradient-to-b from-rose-500/16 to-slate-900/95"
          : "border-amber-400/35 bg-gradient-to-b from-amber-500/12 to-slate-900/95"
      }`}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 min-w-0">
          <span
            className={`inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium ring-1 ${meta.badgeBg} ${meta.badgeText} ${meta.ring}`}
          >
            <AgentIcon agent={approval.agent} size={12} />
            {meta.label}
          </span>
          {isHighRisk && (
            <span className="inline-flex items-center gap-1 rounded-md bg-rose-500/25 px-1.5 py-0.5 text-[10.5px] font-bold text-rose-200 ring-1 ring-rose-400/50">
              <TriangleAlert className="h-3 w-3 text-rose-300" />
              {t("approval.high_risk_badge")}
            </span>
          )}
          <span
            className={`inline-flex items-center gap-1 text-xs font-semibold truncate ${
              isHighRisk ? "text-rose-200" : "text-amber-200"
            }`}
          >
            {!isHighRisk && (
              <ShieldAlert className="h-3.5 w-3.5 text-amber-400 shrink-0" />
            )}
            {approval.tool_name}
          </span>
        </div>

        <span
          className={`tabular-nums text-[11px] font-medium shrink-0 ${
            isHighRisk ? "text-rose-300/95" : "text-amber-300/90"
          }`}
        >
          {hasDeadline ? t("approval.fallback_countdown", { secs: remainSecs }) : t("approval.waiting_for_client")}
        </span>
      </div>

      {isHighRisk && approval.risk_reason && (
        <div className="mt-1.5 rounded-md border border-rose-500/30 bg-rose-950/50 px-2 py-1 text-[10.5px] text-rose-200">
          {t("approval.auto_allow_blocked", { reason: approval.risk_reason })}
        </div>
      )}

      {approval.cwd && (
        <div
          className="mt-1.5 truncate text-[11px] text-slate-400"
          title={approval.cwd}
        >
          {approval.cwd}
        </div>
      )}

      <ApprovalInputBlock summary={approval.summary} rawArgs={approval.raw_args} />

      {showRaw && (
        <pre className="mt-1.5 max-h-28 overflow-auto hud-scroll rounded-lg border border-slate-800 bg-black/50 p-2 font-mono text-[10.5px] text-slate-300">
          {JSON.stringify(approval.raw_args, null, 2)}
        </pre>
      )}

      {hasDeadline && <div className="mt-2.5 h-1 w-full overflow-hidden rounded-full bg-slate-800">
        <div
          className={`h-full rounded-full transition-all duration-200 ${
            isHighRisk ? "bg-rose-500" : "bg-amber-400"
          }`}
          style={{ width: `${pct}%` }}
        />
      </div>}

      {denying ? (
        <div className="mt-2.5 space-y-1.5 rounded-lg border border-rose-500/30 bg-slate-950/80 p-2">
          <div className="flex flex-wrap gap-1">
            {DENY_PRESET_KEYS.map((presetKey) => {
              const label = t(presetKey);
              return (
                <button
                  key={presetKey}
                  type="button"
                  onClick={() => submitDeny(label)}
                  className="rounded-md border border-rose-400/25 bg-rose-500/10 hover:bg-rose-500/25 px-1.5 py-0.5 text-[10.5px] text-rose-200 transition cursor-pointer"
                >
                  {label}
                </button>
              );
            })}
          </div>
          <div className="flex items-center gap-1.5">
            <input
              type="text"
              autoFocus
              value={denyReason}
              onChange={(e) => setDenyReason(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  submitDeny();
                } else if (e.key === "Escape") {
                  e.preventDefault();
                  setDenying(false);
                }
              }}
              placeholder={t("approval.deny_placeholder")}
              className="flex-1 rounded-md border border-slate-700 bg-slate-900 px-2 py-1 text-[11px] text-slate-100 placeholder-slate-500 focus:border-rose-400/60 focus:outline-none"
            />
            <button
              type="button"
              onClick={() => submitDeny()}
              className="rounded-md bg-rose-500/85 hover:bg-rose-400 px-2 py-1 text-[11px] font-semibold text-slate-950 cursor-pointer"
            >
              {t("approval.confirm_deny")}
            </button>
            <button
              type="button"
              onClick={() => setDenying(false)}
              className="rounded-md border border-slate-700 bg-slate-800 px-1.5 py-1 text-[11px] text-slate-300 cursor-pointer"
            >
              {t("approval.cancel")}
            </button>
          </div>
        </div>
      ) : (
        <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onClick={() => onResolve(approval.id, { kind: "allow_once" })}
            className="hud-native-allow flex-1 inline-flex items-center justify-center gap-1 rounded-lg bg-emerald-500/90 hover:bg-emerald-400 px-2.5 py-1.5 text-xs font-semibold text-slate-950 transition cursor-pointer"
          >
            <Check className="h-3.5 w-3.5" />
            {t(sessionOnly ? "interaction.allow_session" : "approval.allow_once")}
          </button>
          {!isHighRisk && approval.allows_session_rule !== false && !sessionOnly && (
            <button
              type="button"
              onClick={() =>
                onResolve(approval.id, { kind: "always_allow_session" })
              }
              className="inline-flex items-center justify-center gap-1 rounded-lg border border-sky-400/30 bg-sky-500/15 hover:bg-sky-500/25 px-2 py-1.5 text-[11px] font-medium text-sky-200 transition cursor-pointer"
              title={t("approval.always_allow_tip")}
            >
              <CheckCheck className="h-3.5 w-3.5" />
              {t("approval.always_allow")}
            </button>
          )}
          <button
            type="button"
            data-drawer-activate
            onClick={() => setDenying(true)}
            className="inline-flex items-center justify-center gap-1 rounded-lg border border-rose-400/30 bg-rose-500/15 hover:bg-rose-500/25 px-2 py-1.5 text-[11px] font-medium text-rose-200 transition cursor-pointer"
          >
            <X className="h-3.5 w-3.5" />
            {t("approval.deny")}
          </button>
          <button
            type="button"
            onClick={() => onResolve(approval.id, { kind: "fallback" })}
            className="inline-flex items-center justify-center rounded-lg border border-slate-700 bg-slate-800/80 hover:bg-slate-700 p-1.5 text-slate-300 transition cursor-pointer"
            title={t("approval.fallback_tip")}
          >
            <CornerUpLeft className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={() => setShowRaw((v) => !v)}
            className="inline-flex items-center justify-center rounded-lg border border-slate-700 bg-slate-800/80 hover:bg-slate-700 p-1.5 text-slate-300 transition cursor-pointer"
            title={t("approval.raw_args_tip")}
          >
            <Code2 className="h-3.5 w-3.5" />
          </button>
        </div>
      )}
    </div>
  );
}
