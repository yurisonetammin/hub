import { useEffect, useState } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

const sample = {
  nodes: [
    { id: "plan", type: "agent_task", role: "Architect", prompt: "Plan the change", needs: [] },
    { id: "gate", type: "human_gate", needs: ["plan"] },
    { id: "code", type: "agent_task", role: "Coder", prompt: "Implement the approved change", needs: ["gate"] },
  ],
};

interface Template { id: string; name: string; spec: unknown }
interface Workflow { id: string; name: string; status: string; nodes: Record<string, { status: string; needs: string[]; summary?: string; task?: string }> }

export function WorkflowView({ room, busy, run, jump }: { room: string; busy: boolean; run: (job: () => Promise<void>) => void; jump: (task: string) => void }) {
  const { t } = useI18n();
  const [spec, setSpec] = useState(JSON.stringify(sample, null, 2));
  const [name, setName] = useState("");
  const [selected, setSelected] = useState("");
  const [valid, setValid] = useState(false);
  const [data, setData] = useState<{templates: Template[]; runs: Workflow[]}>({templates: [], runs: []});
  const call = <T,>(kind: string, fields = {}) => workbenchAction<T>({ kind: "workflow", action: { kind, room, ...fields } });
  const load = () => call<typeof data>("list").then(setData);
  useEffect(() => {
    let active = true;
    const refresh = () => void call<typeof data>("list").then(result => { if (active) setData(result); }).catch(() => {});
    refresh();
    const timer = window.setInterval(refresh, 2500);
    return () => { active = false; window.clearInterval(timer); };
  }, [room]);
  return <div className="wb-stage">
    <h2>{t("workspace.workflow")}</h2>
    <select aria-label={t("workspace.workflow_template")} value={selected} onChange={event => {
      const template = data.templates.find(item => item.id === event.target.value);
      setSelected(event.target.value);
      if (template) { setSpec(JSON.stringify(template.spec, null, 2)); setName(template.name); }
    }}>
      <option value="">{t("workspace.workflow_template")}</option>
      {data.templates.map(template => <option key={template.id} value={template.id}>{template.name}</option>)}
    </select>
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      run(async () => {
        const template = await call<{id: string}>("save", { name, spec: JSON.parse(spec) });
        await load();
        setSelected(template.id);
      });
    }}>
      <input aria-label={t("workspace.workflow_template")} placeholder={t("workspace.workflow_template")} value={name} required maxLength={120} onChange={event => setName(event.target.value)} />
      <textarea aria-label={t("workspace.workflow")} value={spec} rows={8} onChange={event => { setSpec(event.target.value); setSelected(""); setValid(false); }} />
      <button type="button" disabled={busy} onClick={() => run(async () => { await call("validate", {spec: JSON.parse(spec)}); setValid(true); })}>{t("workspace.workflow_validate")}</button>
      <button disabled={busy}>{t("workspace.workflow_save")}</button>
      <button type="button" disabled={busy || !selected} onClick={() => run(async () => { await call("start", { template: selected }); await load(); })}>{t("workspace.workflow_start")}</button>
      {valid && <p>{t("workspace.workflow_valid")}</p>}
    </form>
    {data.runs.map(workflow => <article key={workflow.id} className="wb-entry">
      <strong>{workflow.name}</strong> <small>{t("workspace.status_" + workflow.status)}</small>
      <ul>{Object.entries(workflow.nodes ?? {}).map(([id, step]) => <li key={id}>
        <strong>{id}</strong> {step.needs?.length > 0 && <span>← {step.needs.join(", ")}</span>}
        <small className="wb-status" data-status={step.status}>{t("workspace.status_" + step.status)}</small>
        {step.summary && <p>{step.summary}</p>}
        {step.task && <button type="button" onClick={() => jump(step.task!)}>{t("workspace.open_task")}</button>}
      </li>)}</ul>
    </article>)}
  </div>;
}
