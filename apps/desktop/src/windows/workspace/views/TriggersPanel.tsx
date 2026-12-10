import { useState, type FormEvent } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

export function TriggersPanel({ busy, run }: { busy: boolean; run: (job: () => Promise<void>) => void }) {
  const { t } = useI18n();
  const [expr, setExpr] = useState("0 9 * * 1");
  const [next, setNext] = useState("");
  const submit = (event: FormEvent) => {
    event.preventDefault();
    void run(async () => {
      const result = await workbenchAction<{ next: string }>({ kind: "trigger", action: { kind: "next", expr } });
      setNext(result.next);
    });
  };
  return <form className="wb-stage-form" onSubmit={submit}>
    <h2>{t("workspace.triggers")}</h2>
    <input aria-label={t("workspace.trigger_expr")} value={expr} onChange={event => setExpr(event.target.value)} />
    <button disabled={busy}>{t("workspace.trigger_next")}</button>
    {next && <p>{t("workspace.trigger_at", { time: next })}</p>}
  </form>;
}
