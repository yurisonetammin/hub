import { useI18n } from "../../../i18n";
import type { SessionUsageRef } from "../../../ledgerTypes";

export function SubagentTimeline({ parent, rows }: { parent: SessionUsageRef; rows: SessionUsageRef[] }) {
  const { t } = useI18n();
  const children = rows.filter((row) => row.parent_session_id === parent.session_id && row.agent === parent.agent);
  if (children.length === 0) return null;
  return (
    <section className="hud-settings-card p-3" aria-label={t("clients.subagents")}>
      <div className="mb-2 text-[12px] font-medium" style={{ color: "var(--hud-text)" }}>
        {t("clients.subagents_count", { count: children.length })}
      </div>
      <ol className="space-y-1">
        {children.map((child) => (
          <li key={child.session_id} className="flex items-center justify-between gap-2 text-[12px]" style={{ color: "var(--hud-text-secondary)" }}>
            <span className="truncate">{child.title || child.session_id}</span>
            <span>{child.total_tokens > 0 ? `${child.total_tokens}` : "—"}</span>
          </li>
        ))}
      </ol>
      <p className="mt-2 text-[11px]" style={{ color: "var(--hud-text-muted)" }}>{t("clients.subagent_note")}</p>
    </section>
  );
}
