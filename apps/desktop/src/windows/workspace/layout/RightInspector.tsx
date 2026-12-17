import { X } from "lucide-react";
import { useI18n } from "../../../i18n";
import { PolicyControls, WorktreePanel, type Policy, type Worktree } from "../Coordination";
import { DiffPanel } from "../views/DiffPanel";
import { FilesDrawer } from "../views/FilesDrawer";
import { TimelineGraph } from "../views/TimelineGraph";
import { insertDraft } from "../workspaceApi";
import "../views/inspector.css";

export type InspectorTab = "timeline" | "tasks" | "diff" | "files";

interface TaskItem { id: string; kind: string; text: string; bot?: string; status?: string; at: number }
interface Member { id: string; session: string; name: string; engine?: string }

export function RightInspector({ visible, tab, room, chat, tasks, members, policy, worktrees, busy, onTab, onClose, onJumpTask, onJumpChat, run, onUpdatePolicy, onSavePrompt, onSaveBudget, onCreateWorktree, onTrustWorktree, onCopyPath }: {
  visible: boolean;
  tab: InspectorTab;
  room: string;
  chat: string;
  tasks: TaskItem[];
  members: Member[];
  policy: Policy;
  worktrees: Worktree[] | null;
  busy: boolean;
  onTab: (next: InspectorTab) => void;
  onClose: () => void;
  onJumpTask: (task: string) => void;
  onJumpChat: (room: string, chat: string) => void;
  run: (job: () => Promise<void>) => void;
  onUpdatePolicy: (next: Policy) => void;
  onSavePrompt: (prompt: string) => void;
  onSaveBudget: (daily: number | null, task: number | null) => void;
  onCreateWorktree: (branch: string, base: string) => Promise<boolean>;
  onTrustWorktree: () => Promise<void>;
  onCopyPath: (path: string) => void;
}) {
  const { t } = useI18n();
  const tabs: { id: InspectorTab; label: string }[] = [
    { id: "timeline", label: t("workspace.inspector_timeline") },
    { id: "tasks", label: t("workspace.inspector_tasks") },
    { id: "diff", label: t("workspace.inspector_diff") },
    { id: "files", label: t("workspace.files") },
  ];

  return <aside className="wb-inspector" aria-label={t("workspace.inspector_title")}>
    <div className="wb-insp-head">
      <div className="wb-insp-tabs" role="tablist">
        {tabs.map(item => <button key={item.id} type="button" role="tab" aria-selected={tab === item.id}
          aria-pressed={tab === item.id} onClick={() => onTab(item.id)}>{item.label}</button>)}
      </div>
      <button type="button" className="wb-icon-btn" title={t("workspace.done")} aria-label={t("workspace.done")} onClick={onClose}>
        <X size={14} />
      </button>
    </div>
    <div className="wb-insp-body">
      {visible && tab === "timeline" && <TimelineGraph room={room} chat={chat} onJumpTask={onJumpTask} onJumpChat={onJumpChat} />}
      {tab === "tasks" && <>
        <div className="wb-insp-tasks">
          {tasks.filter(item => item.kind === "task").slice(-20).reverse().map(task =>
            <button key={task.id} type="button" className="wb-insp-task" onClick={() => onJumpTask(task.id)}>
              <div className="wb-tl-head"><strong>@{task.bot || t("workspace.task")}</strong>
                {task.status && <small>{t(`workspace.status_${task.status}`)}</small>}</div>
              <div className="wb-tl-summary">{task.text}</div>
            </button>)}
          {tasks.filter(item => item.kind === "task").length === 0 && <div className="wb-empty"><p>{t("workspace.empty_room")}</p></div>}
        </div>
        {worktrees && <details className="wb-insp-details" open>
          <summary>{t("workspace.worktrees")}</summary>
          <WorktreePanel key={room} items={worktrees} disabled={busy} create={onCreateWorktree} copy={onCopyPath} trust={onTrustWorktree} />
        </details>}
        {room && <details className="wb-insp-details">
          <summary>{t("workspace.commander")} & {t("workspace.budget_daily")}</summary>
          <PolicyControls key={room} policy={policy} members={members} disabled={busy} update={onUpdatePolicy}
            savePrompt={onSavePrompt} saveBudget={onSaveBudget} />
        </details>}
      </>}
      {tab === "diff" && room && <DiffPanel room={room} busy={busy} run={run} />}
      {tab === "files" && room && <FilesDrawer room={room} busy={busy} run={run} onInsert={path => insertDraft(room, chat, path)} />}
    </div>
  </aside>;
}
