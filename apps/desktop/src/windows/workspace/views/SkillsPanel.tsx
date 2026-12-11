import { useEffect, useState, type FormEvent } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

interface Skill { id: string; name: string; description: string; enabled: boolean }

export function SkillsPanel({ room, busy, run }: { room: string; busy: boolean; run: (job: () => Promise<void>) => void }) {
  const { t } = useI18n();
  const [skills, setSkills] = useState<Skill[]>([]);
  const [name, setName] = useState("");
  const [goal, setGoal] = useState("");
  const [steps, setSteps] = useState("");
  const [draft, setDraft] = useState("");
  const [copied, setCopied] = useState(false);
  const [preview, setPreview] = useState("");
  const load = () => workbenchAction<Skill[]>({ kind: "skills", action: { kind: "list", room } }).then(setSkills);
  useEffect(() => { setPreview(""); void load().catch(() => {}); }, [room]);
  const distill = (event: FormEvent) => {
    event.preventDefault();
    void run(async () => {
      const result = await workbenchAction<{ markdown: string }>({ kind: "skills", action: { kind: "distill", name, goal, steps } });
      setDraft(result.markdown);
      setCopied(false);
    });
  };
  return <div>
    <h2>{t("workspace.skills")}</h2>
    {skills.map(skill => <article key={skill.id} className="wb-entry">
      <label><input type="checkbox" checked={skill.enabled} disabled={busy} onChange={event => {
        const enabled = event.target.checked;
        run(async () => { await workbenchAction({ kind: "skills", action: { kind: "set_enabled", room, id: skill.id, enabled } }); await load(); });
      }} />{skill.name}</label>
      <p>{skill.description}</p>
      <button type="button" disabled={busy} onClick={() => run(async () => {
        const result = await workbenchAction<{ markdown: string }>({ kind: "skills", action: { kind: "read", room, id: skill.id } });
        setPreview(result.markdown);
      })}>{t("workspace.skill_read")}</button>
    </article>)}
    {preview && <pre className="wb-preview">{preview}</pre>}
    <form className="wb-stage-form" onSubmit={distill}>
      <input aria-label={t("workspace.distill_name")} value={name} required onChange={event => setName(event.target.value)} />
      <input aria-label={t("workspace.distill_goal")} value={goal} required onChange={event => setGoal(event.target.value)} />
      <textarea aria-label={t("workspace.distill_steps")} value={steps} required onChange={event => setSteps(event.target.value)} />
      <button disabled={busy}>{t("workspace.distill")}</button>
    </form>
    {draft && <>
      <textarea aria-label={t("workspace.distill")} value={draft} onChange={event => setDraft(event.target.value)} />
      <button type="button" disabled={busy} onClick={() => run(async () => {
        await workbenchAction({ kind: "skills", action: { kind: "save", room, name, markdown: draft } });
        setDraft("");
        await load();
      })}>{t("workspace.skill_save")}</button>
      <button type="button" onClick={() => void navigator.clipboard.writeText(draft).then(() => setCopied(true))}>{copied ? t("workspace.copied") : t("workspace.distill_copy")}</button>
    </>}
  </div>;
}
