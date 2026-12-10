import { useState } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

const sample = {
  nodes: [
    { id: "plan", type: "agent_task", role: "Architect", needs: [] },
    { id: "gate", type: "human_gate", needs: ["plan"] },
    { id: "code", type: "agent_task", role: "Coder", needs: ["gate"] },
  ],
};

export function WorkflowView({ busy, run }: { busy: boolean; run: (job: () => Promise<void>) => void }) {
  const { t } = useI18n();
  const [spec, setSpec] = useState(JSON.stringify(sample, null, 2));
  const [state, setState] = useState("");
  const [gate, setGate] = useState("gate");
  const [summary, setSummary] = useState(t("workspace.workflow_summary"));
  const parsed = () => JSON.parse(spec) as unknown;
  return <div className="wb-stage">
    <h2>{t("workspace.workflow")}</h2>
    <textarea aria-label={t("workspace.workflow")} value={spec} rows={8} onChange={event => setSpec(event.target.value)} />
    <div className="wb-stage-form">
      <button type="button" disabled={busy} onClick={() => void run(async () => { await workbenchAction({ kind: "workflow", action: { kind: "validate", spec: parsed() } }); setState(t("workspace.workflow_valid")); })}>{t("workspace.workflow_validate")}</button>
      <button type="button" disabled={busy} onClick={() => void run(async () => { setState(JSON.stringify(await workbenchAction({ kind: "workflow", action: { kind: "start", spec: parsed() } }), null, 2)); })}>{t("workspace.workflow_start")}</button>
    </div>
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      void run(async () => {
        const current = state ? JSON.parse(state) as unknown : await workbenchAction({ kind: "workflow", action: { kind: "start", spec: parsed() } });
        const next = await workbenchAction({ kind: "workflow", action: { kind: "release", spec: parsed(), state: current, gate, summary } });
        setState(JSON.stringify(next, null, 2));
      });
    }}>
      <input aria-label={t("workspace.workflow_gate")} value={gate} onChange={event => setGate(event.target.value)} />
      <input aria-label={t("workspace.workflow_summary")} value={summary} onChange={event => setSummary(event.target.value)} />
      <button disabled={busy}>{t("workspace.workflow_release")}</button>
    </form>
    {state && <pre className="wb-preview"><code>{state}</code></pre>}
  </div>;
}
