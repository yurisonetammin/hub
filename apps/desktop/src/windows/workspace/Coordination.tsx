import { InteractionCard, type ApprovalCard } from "./chat/InteractionCard";
import { useState } from "react";
import { ArrowUpRight, GitBranch, Pause, Play } from "lucide-react";
import { useI18n } from "../../i18n";

export interface Policy { commander: string | null; paused: boolean; parallel: number; commanderPrompt?: string | null; dailyBudget?: number | null; taskBudget?: number | null }
export interface Child { id: string; bot: string; status: string; text: string }
export interface Attention {
  id: string; room: string; roomName?: string; project?: string; botId?: string; bot?: string; text: string; status: string;
  result?: string | null; detail?: string | null; kind?: string;
  gate?: string;
  approval?: ApprovalCard;
}
export const DEFAULT_POLICY: Policy = {commander: null, paused: false, parallel: 2};

export function PolicyControls({policy, members, disabled, update, saveBudget, savePrompt}: {
  policy: Policy; members: {id: string; name: string}[]; disabled: boolean; update: (policy: Policy) => void;
  savePrompt?: (prompt: string) => void;
  saveBudget?: (daily: number | null, task: number | null) => void;
}) {
  const {t} = useI18n();
  const [prompt, setPrompt] = useState(policy.commanderPrompt ?? "");
  const [daily, setDaily] = useState(policy.dailyBudget == null ? "" : String(policy.dailyBudget));
  const [taskBudget, setTaskBudget] = useState(policy.taskBudget == null ? "" : String(policy.taskBudget));
  const numberOrNull = (value: string) => value.trim() === "" ? null : Number(value);
  return <div className="wb-policy">
    {savePrompt && <form className="wb-stage-form" onSubmit={event => { event.preventDefault(); savePrompt(prompt); }}>
      <textarea aria-label={t("workspace.commander_prompt")} placeholder={t("workspace.commander_prompt")} value={prompt} maxLength={8000} onChange={event => setPrompt(event.target.value)} />
      <button disabled={disabled}>{t("workspace.save_commander_prompt")}</button>
    </form>}
    <label>{t("workspace.commander")}<select value={policy.commander ?? ""} disabled={disabled} onChange={e => update({...policy, commander: e.target.value || null})}>
      <option value="">{t("workspace.no_commander")}</option>
      {members.map(bot => <option key={bot.id} value={bot.id}>{bot.name}</option>)}
    </select></label>
    <label>{t("workspace.parallel")}<select value={policy.parallel} disabled={disabled} onChange={e => update({...policy, parallel: Number(e.target.value)})}>
      {Array.from({length: 16}, (_, index) => index + 1).map(limit => <option key={limit} value={limit}>{limit}</option>)}
    </select></label>
    <button type="button" title={t("workspace.pause_help")} disabled={disabled} onClick={() => update({...policy, paused: !policy.paused})}>
      {policy.paused ? <Play size={15} /> : <Pause size={15} />}{t(policy.paused ? "workspace.resume" : "workspace.pause")}
    </button>
    {saveBudget && <>
      <label>{t("workspace.budget_daily")}<input aria-label={t("workspace.budget_daily")} value={daily} onChange={event => setDaily(event.target.value)} /></label>
      <label>{t("workspace.budget_task")}<input aria-label={t("workspace.budget_task")} value={taskBudget} onChange={event => setTaskBudget(event.target.value)} /></label>
      <button type="button" disabled={disabled} onClick={() => saveBudget(numberOrNull(daily), numberOrNull(taskBudget))}>{t("workspace.budget_save")}</button>
    </>}
  </div>;
}

export function TaskRelations({parent, children, notice, jump}: {
  parent?: string | null; children?: Child[]; notice?: string | null; jump: (task: string) => void;
}) {
  const {t} = useI18n();
  const feedback = notice === "failed" || notice === "uncertain";
  if (!parent && !children?.length) return null;
  return <div className="wb-task-links">
    {parent && <button type="button" className="wb-subtle" onClick={() => jump(parent)}><ArrowUpRight size={13} />{t("workspace.parent_task")}</button>}
    {feedback && <small>{t(notice === "failed" ? "workspace.notice_failed" : "workspace.notice_uncertain")}</small>}
    {children?.length ? <ul aria-label={t("workspace.child_tasks")}>
      {children.map(child => <li key={child.id}>
        <button type="button" title={child.text} onClick={() => jump(child.id)}>
          <strong>@{child.bot}</strong><span>{child.text}</span><small>{t(`workspace.status_${child.status}`)}</small>
        </button>
      </li>)}
    </ul> : null}
  </div>;
}

export function AttentionPanel({items, disabled, jump, open, acknowledge, resolve}: {
  items: Attention[]; disabled: boolean; jump: (task: string) => void; open: (room: string, bot: string) => void;
  acknowledge: (task: string) => void; resolve: (item: Attention, action: string, fields?: Record<string, unknown>) => void;
}) {
  const {t} = useI18n();
  return <div className="wb-feed">
    {items.length ? items.map(item => <article key={[item.kind, item.id, item.gate].join("-")} className="wb-entry" data-kind="task">
      <div className="wb-entry-meta"><strong>@{item.bot || t("workspace.inbox")}</strong><small>{item.project} · {item.roomName}</small>
        <span className="wb-status" data-status={item.status}>{t(`workspace.status_${item.status}`)}</span></div>
      {item.approval ? <InteractionCard key={item.approval.token} approval={item.approval} disabled={disabled}
        risk={t("workspace.high_risk")} allow={t("workspace.inbox_allow")} deny={t("workspace.inbox_deny")}
        onSubmit={(action, fields) => resolve(item, action, fields)} /> : <p>{item.result || item.detail || item.text}</p>}
      {item.kind === "workflow_gate" && <form className="wb-stage-form" onSubmit={event => {
        event.preventDefault();
        resolve(item, "resolve", { approve: true, summary: new FormData(event.currentTarget).get("summary") });
      }}>
        <input name="summary" aria-label={t("workspace.workflow_summary")} placeholder={t("workspace.workflow_summary")} maxLength={4000} />
        <button disabled={disabled}>{t("workspace.workflow_release")}</button>
        <button type="button" disabled={disabled} onClick={() => resolve(item, "resolve", { approve: false })}>{t("workspace.workflow_abort")}</button>
      </form>}
      <div className="wb-actions">
        {item.kind === "task_attention" && <button disabled={disabled} onClick={() => jump(item.id)}>{t("workspace.open_task")}</button>}
        {item.botId && <button disabled={disabled} onClick={() => open(item.room, item.botId!)}>{t("workspace.open_original")}</button>}
        {item.status === "failed" && item.kind !== "managed_approval" && <button disabled={disabled} onClick={() => acknowledge(item.id)}>{t("workspace.ack_failure")}</button>}
        {item.kind === "media_draft" && <button disabled={disabled} onClick={() => resolve(item, "approve")}>{t("workspace.media_submit")}</button>}
      </div>
    </article>) : <div className="wb-empty"><h2>{t("workspace.inbox_empty")}</h2></div>}
  </div>;
}

export interface Worktree { path: string; branch: string | null }

export function WorktreePanel({items, disabled, create, copy, trust}: {
  items: Worktree[]; disabled: boolean; create: (branch: string, base: string) => Promise<boolean>; copy: (path: string) => void; trust: () => Promise<void>;
}) {
  const {t} = useI18n();
  const [branch, setBranch] = useState("");
  const [base, setBase] = useState("HEAD");
  const [needsTrust, setNeedsTrust] = useState(false);
  return <div className="wb-worktrees">
    <h2><GitBranch size={15} />{t("workspace.worktrees")}</h2>
    {items.map(tree => <div key={tree.path} className="wb-worktree"><strong>{tree.branch ?? t("workspace.detached")}</strong>
      <small title={tree.path}>{tree.path}</small><button type="button" onClick={() => copy(tree.path)}>{t("workspace.copy_path")}</button>
    </div>)}
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      void create(branch, base).then(setNeedsTrust);
    }}>
      <input aria-label={t("workspace.worktree_branch")} value={branch} placeholder={t("workspace.worktree_branch")} onChange={event => setBranch(event.target.value)} />
      <input aria-label={t("workspace.worktree_base")} value={base} onChange={event => setBase(event.target.value)} />
      <button disabled={disabled}>{t("workspace.new_worktree")}</button>
    </form>
    {needsTrust && <div className="wb-info" role="group">
      <p>{t("workspace.worktree_trust_body")}</p>
      <button type="button" disabled={disabled} onClick={() => void trust().then(() => setNeedsTrust(false))}>{t("workspace.trust")}</button>
    </div>}
    <small>{t("workspace.worktree_hint")}</small>
  </div>;
}
