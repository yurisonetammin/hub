import { useEffect, useState, type FormEvent } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

interface Skill { id: string; name: string; description: string }

export function SkillsPanel({ room, busy, run }: { room: string; busy: boolean; run: (job: () => Promise<void>) => void }) {
  const { t } = useI18n();
  const [skills, setSkills] = useState<Skill[]>([]);
  const [name, setName] = useState("");
  const [goal, setGoal] = useState("");
  const [steps, setSteps] = useState("");
  const [draft, setDraft] = useState("");
  const [copied, setCopied] = useState(false);
  useEffect(() => { void workbenchAction<Skill[]>({ kind: "skills", action: { kind: "list", room } }).then(setSkills).catch(() => {}); }, [room]);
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
    {skills.map(skill => <article key={skill.id} className="wb-entry"><strong>{skill.name}</strong><p>{skill.description}</p></article>)}
    <form className="wb-stage-form" onSubmit={distill}>
      <input aria-label={t("workspace.distill_name")} value={name} required onChange={event => setName(event.target.value)} />
      <input aria-label={t("workspace.distill_goal")} value={goal} required onChange={event => setGoal(event.target.value)} />
      <textarea aria-label={t("workspace.distill_steps")} value={steps} required onChange={event => setSteps(event.target.value)} />
      <button disabled={busy}>{t("workspace.distill")}</button>
    </form>
    {draft && <>
      <textarea readOnly aria-label={t("workspace.distill")} value={draft} />
      <button type="button" onClick={() => void navigator.clipboard.writeText(draft).then(() => setCopied(true))}>{copied ? t("workspace.copied") : t("workspace.distill_copy")}</button>
    </>}
  </div>;
}
