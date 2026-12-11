import { useState } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

export function DistillTask({room, task, busy, run}: {room: string; task: string; busy: boolean; run: (job: () => Promise<void>) => void}) {
  const {t} = useI18n();
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [draft, setDraft] = useState("");
  if (!open) return <button type="button" className="wb-subtle" disabled={busy} onClick={() => setOpen(true)}>{t("workspace.distill")}</button>;
  return <form className="wb-stage-form" onSubmit={event => {
    event.preventDefault();
    run(async () => {
      if (draft) {
        await workbenchAction({ kind: "skills", action: { kind: "save", room, name, markdown: draft } });
        setOpen(false);
        setDraft("");
        setName("");
      } else {
        const result = await workbenchAction<{markdown: string}>({ kind: "skills", action: { kind: "distill_task", room, task, name } });
        setDraft(result.markdown);
      }
    });
  }}>
    <input aria-label={t("workspace.distill_name")} placeholder={t("workspace.distill_name")} value={name} required maxLength={64} onChange={event => setName(event.target.value)} />
    {draft && <textarea aria-label={t("workspace.distill")} rows={12} value={draft} onChange={event => setDraft(event.target.value)} />}
    <button disabled={busy}>{t(draft ? "workspace.skill_save" : "workspace.distill")}</button>
    <button type="button" onClick={() => setOpen(false)}>{t("workspace.done")}</button>
  </form>;
}
