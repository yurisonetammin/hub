import { useEffect, useRef, useState } from "react";
import type { HudSnapshot, SessionStatus } from "../types";
import type { ArrivalPulseResult, PulseOrigin } from "./types";

const COLOR_APPROVAL = "#f59e0b";
const COLOR_HIGH_RISK = "#fb7185";
const COLOR_DONE = "#34d399";
const COLOR_ERROR = "#fb7185";
const COLOR_WAITING_INPUT = "#a78bfa";
const COLOR_ACTIVE = "#38bdf8";

function resolveOriginFromSnapshot(snapshot: HudSnapshot): PulseOrigin {
  const cfg = snapshot.config as HudSnapshot["config"] & { hud_mode?: string };
  if (cfg.hud_mode === "notch") return "top";
  switch (cfg.dock_side) {
    case "left":
      return "left";
    case "right":
      return "right";
    case "top":
      return "top";
    case "bottom":
      return "bottom";
    default:
      return "center";
  }
}

/**
 * Watches `HudSnapshot` transitions and emits a directional arrival pulse
 * whenever a new approval request arrives, a session finishes/errors, or
 * an active session status transition occurs.
 */
export function useArrivalPulse(
  snapshot: HudSnapshot | null | undefined,
): ArrivalPulseResult {
  const [pulse, setPulse] = useState<ArrivalPulseResult>({
    pulseSeq: 0,
    pulseColor: COLOR_ACTIVE,
    pulseOrigin: "center",
  });

  const hydratedRef = useRef(false);
  const seenApprovalsRef = useRef<Set<string>>(new Set());
  const sessionStatusesRef = useRef<Map<string, SessionStatus>>(new Map());

  useEffect(() => {
    if (!snapshot) return;

    const currentApprovals = new Set(snapshot.approvals.map((a) => a.id));
    const currentSessions = new Map<string, SessionStatus>(
      snapshot.sessions.map((s) => [s.id, s.status]),
    );

    if (!hydratedRef.current) {
      hydratedRef.current = true;
      seenApprovalsRef.current = currentApprovals;
      sessionStatusesRef.current = currentSessions;
      return;
    }

    let nextColor: string | null = null;
    let priority = 0;

    // 1. Highest priority: brand-new approval request
    for (const approval of snapshot.approvals) {
      if (!seenApprovalsRef.current.has(approval.id)) {
        const isHigh = approval.risk_level === "high";
        const candidatePriority = isHigh ? 5 : 4;
        if (candidatePriority > priority) {
          priority = candidatePriority;
          nextColor = isHigh ? COLOR_HIGH_RISK : COLOR_APPROVAL;
        }
      }
    }

    // 2. Session status transitions (error, done, waiting_input, newly running)
    for (const session of snapshot.sessions) {
      const prevStatus = sessionStatusesRef.current.get(session.id);
      if (prevStatus === session.status) continue;

      if (session.status === "error" && priority < 4) {
        priority = 4;
        nextColor = COLOR_ERROR;
      } else if (session.status === "waiting_approval" && priority < 4) {
        priority = 4;
        nextColor = COLOR_APPROVAL;
      } else if (session.status === "done" && prevStatus !== undefined && priority < 3) {
        priority = 3;
        nextColor = COLOR_DONE;
      } else if (session.status === "waiting_input" && priority < 3) {
        priority = 3;
        nextColor = COLOR_WAITING_INPUT;
      } else if (
        session.status === "running" &&
        (prevStatus === undefined || prevStatus === "idle" || prevStatus === "done") &&
        priority < 2
      ) {
        priority = 2;
        nextColor = COLOR_ACTIVE;
      }
    }

    seenApprovalsRef.current = currentApprovals;
    sessionStatusesRef.current = currentSessions;

    if (nextColor) {
      const origin = resolveOriginFromSnapshot(snapshot);
      setPulse((prev) => ({
        pulseSeq: prev.pulseSeq + 1,
        pulseColor: nextColor,
        pulseOrigin: origin,
      }));
    }
  }, [snapshot]);

  return pulse;
}
