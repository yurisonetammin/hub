import { useCallback, useEffect, useState } from "react";
import { api } from "../../../api";
import { ApprovalCard } from "../../ApprovalCard";
import { useI18n } from "../../../i18n";
import type { AgentKind, ApprovalDecision, ApprovalRequest } from "../../../types";
import { uniqueBy } from "../approvalInput";

/**
 * Opens the pending requests that belong to one session, straight from the
 * session row. The statistics window has no live approval list of its own, so
 * the snapshot is read on demand and kept fresh through `hud://snapshot`.
 * Repeated events collapse to one card per request id.
 */
export function SessionRequestPanel({
  agent,
  sessionId,
  onClose,
}: {
  agent: AgentKind;
  sessionId: string;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const [approvals, setApprovals] = useState<ApprovalRequest[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    try {
      const snapshot = await api.getSnapshot();
      const mine = snapshot.approvals.filter(
        (approval) => approval.session_id === sessionId && approval.agent === agent,
      );
      setApprovals(uniqueBy(mine, (approval) => approval.id));
      setError(null);
    } catch (err) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  }, [agent, sessionId]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    let off: (() => void) | undefined;
    void api
      .subscribeSnapshot(() => {
        void load();
      })
      .then((unlisten) => {
        off = unlisten;
      })
      .catch(() => {});
    return () => {
      if (off) off();
    };
  }, [load]);

  const resolve = async (approvalId: string, decision: ApprovalDecision) => {
    try {
      if (!(await api.resolveApproval(approvalId, decision))) {
        setError(t("interaction.request_changed"));
      }
    } catch (err) {
      setError(String(err));
    }
    await load();
  };

  return (
    <div className="mt-2 space-y-2 border-t pt-2" style={{ borderColor: "var(--hud-card-border)" }}>
      <div className="flex items-center justify-between gap-2">
        <span className="text-[10.5px] font-medium" style={{ color: "var(--hud-text-secondary)" }}>
          {t("approval.session_requests", { count: approvals.length })}
        </span>
        <button
          type="button"
          onClick={onClose}
          className="cursor-pointer rounded px-1.5 py-0.5 text-[10.5px]"
          style={{ color: "var(--hud-text-muted)" }}
        >
          {t("approval.close_requests")}
        </button>
      </div>
      {loading && (
        <p className="text-[10.5px]" style={{ color: "var(--hud-text-muted)" }}>
          {t("approval.loading_requests")}
        </p>
      )}
      {!loading && approvals.length === 0 && !error && (
        <p className="text-[10.5px]" style={{ color: "var(--hud-text-muted)" }}>
          {t("approval.no_requests")}
        </p>
      )}
      {approvals.map((approval) => (
        <ApprovalCard
          key={approval.id}
          approval={approval}
          onResolve={(id, decision) => void resolve(id, decision)}
        />
      ))}
      {error && (
        <p role="alert" className="text-[10.5px] text-rose-400">
          {error}
        </p>
      )}
    </div>
  );
}
