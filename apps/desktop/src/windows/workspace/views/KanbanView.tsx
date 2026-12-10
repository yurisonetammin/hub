import { useI18n } from "../../../i18n";

export interface BoardTask {
  id: string;
  kind?: string;
  text: string;
  status?: string;
  bot?: string;
  costUsd?: number | null;
  tokensIn?: number | null;
  tokensOut?: number | null;
}

const columns = [
  { id: "queued", title: "workspace.kanban_queued", match: (status?: string) => status === "queued" },
  { id: "running", title: "workspace.kanban_running", match: (status?: string) => status === "sent" || status === "waiting" || status === "dispatching" },
  { id: "blocked", title: "workspace.kanban_blocked", match: (status?: string) => ["needs_input", "approval", "offline", "uncertain", "failed"].includes(status ?? "") },
  { id: "done", title: "workspace.kanban_done", match: (status?: string) => status === "completed" || status === "closed" },
];

export function KanbanView({ items, onOpen }: { items: BoardTask[]; onOpen: (id: string) => void }) {
  const { t } = useI18n();
  const tasks = items.filter(item => item.kind === "task" || item.status);
  return <div className="wb-kanban">
    {columns.map(column => <section key={column.id}>
      <h2>{t(column.title)}</h2>
      {tasks.filter(item => column.match(item.status)).map(item => <button type="button" key={item.id} className="wb-card" onClick={() => onOpen(item.id)}>
        <strong>{item.bot ? `@${item.bot}` : t("workspace.you")}</strong>
        <span>{item.text}</span>
        {typeof item.costUsd === "number" && <small>{t("workspace.cost", { usd: item.costUsd.toFixed(4) })}</small>}
        {(typeof item.tokensIn === "number" || typeof item.tokensOut === "number") && <small>{t("workspace.tokens", { input: item.tokensIn ?? 0, output: item.tokensOut ?? 0 })}</small>}
      </button>)}
    </section>)}
  </div>;
}
