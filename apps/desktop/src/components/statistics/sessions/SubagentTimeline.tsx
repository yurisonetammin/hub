import { useMemo } from "react";
import { useI18n } from "../../../i18n";
import type { SessionUsageRef } from "../../../ledgerTypes";

function sessionFamily(selected: SessionUsageRef, rows: SessionUsageRef[]) {
  const related = rows.filter((row) => row.agent === selected.agent);
  const byId = new Map(related.map((row) => [row.session_id, row]));
  let root = selected;
  const ancestors = new Set([root.session_id]);
  while (root.parent_session_id) {
    const parent = byId.get(root.parent_session_id);
    if (!parent || ancestors.has(parent.session_id)) break;
    ancestors.add(parent.session_id);
    root = parent;
  }

  const children = new Map<string, SessionUsageRef[]>();
  for (const row of related) {
    if (!row.parent_session_id) continue;
    const siblings = children.get(row.parent_session_id) ?? [];
    if (!children.has(row.parent_session_id)) children.set(row.parent_session_id, siblings);
    siblings.push(row);
  }
  for (const siblings of children.values()) {
    siblings.sort((a, b) => a.first_at_ms - b.first_at_ms || a.session_id.localeCompare(b.session_id));
  }

  const seen = new Set<string>();
  const result: { row: SessionUsageRef; depth: number }[] = [];
  const walk = (row: SessionUsageRef, depth: number) => {
    if (seen.has(row.session_id)) return;
    seen.add(row.session_id);
    result.push({ row, depth });
    for (const child of children.get(row.session_id) ?? []) walk(child, depth + 1);
  };
  walk(root, 0);
  return result;
}

export function SubagentTimeline({ selected, rows, onSelect }: {
  selected: SessionUsageRef;
  rows: SessionUsageRef[];
  onSelect: (row: SessionUsageRef) => void;
}) {
  const { t } = useI18n();
  const family = useMemo(() => sessionFamily(selected, rows), [selected, rows]);
  if (family.length <= 1) return null;
  return (
    <details open className="hud-settings-card p-3" aria-label={t("clients.subagents")}>
      <summary className="mb-2 cursor-pointer text-[12px] font-medium" style={{ color: "var(--hud-text)" }}>
        {t("clients.subagents_count", { count: family.length - 1 })}
      </summary>
      <ol className="space-y-1">
        {family.map(({ row, depth }) => (
          <li key={row.session_id} style={{ paddingInlineStart: Math.min(depth, 6) * 12 }}>
            <button type="button" onClick={() => onSelect(row)} aria-current={row.session_id === selected.session_id}
              className="flex w-full items-center justify-between gap-2 rounded-md px-1 py-1 text-start text-[12px] hover:bg-white/10 aria-[current=true]:font-semibold"
              style={{ color: row.session_id === selected.session_id ? "var(--hud-accent)" : "var(--hud-text-secondary)" }}>
              <span className="truncate">{row.title || row.session_id}</span>
              <span className="tabular-nums">{row.total_tokens > 0 ? row.total_tokens.toLocaleString() : "—"}</span>
            </button>
          </li>
        ))}
      </ol>
      <p className="mt-2 text-[11px]" style={{ color: "var(--hud-text-muted)" }}>{t("clients.subagent_note")}</p>
    </details>
  );
}
