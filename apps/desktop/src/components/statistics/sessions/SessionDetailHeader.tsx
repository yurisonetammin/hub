import { useState } from "react";
import { ArrowUpRight } from "lucide-react";
import { api } from "../../../api";
import { useI18n } from "../../../i18n";
import type { SessionUsageDetail, SessionUsageRef, SessionView } from "../../../types";
import { AgentIcon, getAgentMeta } from "../../AgentBadge";
import {
  fmtDurationMin,
  fmtRelativeAge,
  fmtStartedWeekday,
  resolveSessionPath,
  resolveSessionTitle,
} from "./sessionHelpers";

interface Props {
  selected: SessionUsageRef;
  detail: SessionUsageDetail | null;
  live?: SessionView | null;
  light: boolean;
  now: number;
  onToast?: (msg: string) => void;
}

export function SessionDetailHeader({
  selected,
  detail,
  live,
  light,
  now,
  onToast,
}: Props) {
  const { t, resolvedLang } = useI18n();
  const [jumping, setJumping] = useState(false);

  const title = resolveSessionTitle(selected, live);
  const fullPath = resolveSessionPath(selected, live);
  const firstMs = detail?.first_at_ms ?? selected.first_at_ms;
  const lastMs = detail?.last_at_ms ?? selected.last_at_ms;
  const meta = getAgentMeta(selected.agent);
  const surface = live?.client_surface ?? selected.client_surface;

  const handleJump = async () => {
    if (jumping) return;
    setJumping(true);
    try {
      const target = await api.jumpToSession(selected.session_id, {
        agent: selected.agent,
        cwd: fullPath || null,
      });
      onToast?.(t("sessions.jump_ok", { target: target || title }));
    } catch (err) {
      onToast?.(t("sessions.jump_fail", { err: String(err) }));
    } finally {
      setJumping(false);
    }
  };

  return (
    <div className="space-y-2 pb-1">
      <div className="flex items-start justify-between gap-3">
        <h2
          className="min-w-0 flex-1 break-words text-[19px] font-bold leading-snug tracking-tight"
          style={{ color: "var(--hud-text)" }}
          title={title}
        >
          {title}
        </h2>
        <button
          type="button"
          disabled={jumping}
          onClick={() => void handleJump()}
          className="inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-lg border px-2.5 py-1 text-[11.5px] font-medium transition hover:opacity-90 disabled:opacity-50"
          style={{
            backgroundColor: "var(--hud-card)",
            borderColor: "var(--hud-border)",
            color: "var(--hud-text)",
          }}
        >
          <span>{t("sessions.back_to_session")}</span>
          <ArrowUpRight className="h-3.5 w-3.5 opacity-75" />
        </button>
      </div>

      <div
        className="flex flex-wrap items-center gap-x-2.5 gap-y-1 text-[11.5px]"
        style={{ color: "var(--hud-text-muted)" }}
      >
        <span
          className="rounded-md px-1.5 py-0.5 text-[10.5px] font-medium"
          style={{
            backgroundColor: "var(--hud-secondary, rgba(255,255,255,0.08))",
            color: "var(--hud-text-secondary)",
          }}
        >
          {fmtRelativeAge(lastMs, now, t)}
        </span>
        <span className="inline-flex items-center gap-1.5" style={{ color: "var(--hud-text-secondary)" }}>
          <AgentIcon agent={selected.agent} size={13} light={light} />
          <span>{selected.model || detail?.model}</span>
        </span>
        {fullPath && (
          <span
            className="select-text break-all font-mono text-[11px]"
            style={{ color: "var(--hud-text-secondary)" }}
            title={fullPath}
          >
            · {fullPath}
          </span>
        )}
        <span>
          · {meta.label}
          {surface ? ` ${surface}` : ""}
        </span>
        <span>· {t("sessions.started_at", { time: fmtStartedWeekday(firstMs, resolvedLang) })}</span>
        <span>· {t("sessions.duration", { dur: fmtDurationMin(firstMs, lastMs) })}</span>
      </div>
    </div>
  );
}
