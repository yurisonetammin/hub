import { useEffect, useState, type FormEvent } from "react";
import { useI18n } from "../../i18n";
import { stageAction, workbenchAction } from "./workspaceApi";
import type { Worktree } from "./Coordination";

interface EngineRow { id: string; label: string; installed?: boolean }
interface Created { id: string }

export function ManagedCreateForm({ room, busy, onCreated, onClose }: {
  room: string;
  busy: boolean;
  onCreated: (chat: Created) => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const [engines, setEngines] = useState<EngineRow[]>([]);
  const [worktrees, setWorktrees] = useState<Worktree[]>([]);
  const [name, setName] = useState("");
  const [engine, setEngine] = useState("codex");
  const [model, setModel] = useState("");
  const [reasoning, setReasoning] = useState("");
  const [sandbox, setSandbox] = useState("workspace-write");
  const [approval, setApproval] = useState("on-request");
  const [cwd, setCwd] = useState("");
  useEffect(() => {
    void workbenchAction<{ engines: EngineRow[] }>({ kind: "engines" }).then(result => setEngines(result.engines)).catch(() => {});
    void workbenchAction<Worktree[]>({ kind: "worktrees", room }).then(setWorktrees).catch(() => {});
  }, [room]);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    void stageAction<Created>("managed", "create", {
      room, name, engine, cwd: cwd || null, model: model || null, reasoning: reasoning || null, sandbox, approval,
    }).then(onCreated);
  };
  return <form className="wb-stage-form" onSubmit={submit}>
    <input aria-label={t("workspace.conversation")} value={name} maxLength={64} required onChange={event => setName(event.target.value)} />
    <select aria-label={t("workspace.managed_engine")} value={engine} onChange={event => setEngine(event.target.value)}>
      {engines.map(item => <option key={item.id} value={item.id}>{item.label} · {t(item.installed ? "workspace.engine_ready" : "workspace.engine_missing")}</option>)}
    </select>
    <input aria-label={t("workspace.model")} value={model} maxLength={80} placeholder={t("workspace.model")} onChange={event => setModel(event.target.value)} />
    <input aria-label={t("workspace.reasoning")} value={reasoning} maxLength={40} placeholder={t("workspace.reasoning")} onChange={event => setReasoning(event.target.value)} />
    <select aria-label={t("workspace.sandbox")} value={sandbox} onChange={event => setSandbox(event.target.value)}>
      {["read-only", "workspace-write", "danger-full-access"].map(item => <option key={item}>{item}</option>)}
    </select>
    <select aria-label={t("workspace.approval_policy")} value={approval} onChange={event => setApproval(event.target.value)}>
      {["untrusted", "on-failure", "on-request", "never"].map(item => <option key={item}>{item}</option>)}
    </select>
    <select aria-label={t("workspace.worktrees")} value={cwd} onChange={event => setCwd(event.target.value)}>
      <option value="">{t("workspace.project_folder")}</option>
      {worktrees.map(item => <option key={item.path} value={item.path}>{item.branch || item.path}</option>)}
    </select>
    <button disabled={busy}>{t("workspace.create")}</button>
    <button type="button" onClick={onClose}>{t("workspace.done")}</button>
  </form>;
}
