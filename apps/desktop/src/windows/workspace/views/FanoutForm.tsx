import { useState, type FormEvent } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

export function FanoutForm({ room, members, busy, run }: {
  room: string;
  members: { id: string; name: string }[];
  busy: boolean;
  run: (job: () => Promise<void>) => void;
}) {
  const { t } = useI18n();
  const [prompt, setPrompt] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const [result, setResult] = useState("");
  const toggle = (id: string) => setPicked(current => current.includes(id) ? current.filter(item => item !== id) : [...current, id]);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    void run(async () => {
      const created = await workbenchAction<{ group: string; items: { worktree?: string | null }[] }>({ kind: "board", action: { kind: "fanout", room, prompt, members: picked } });
      setResult(t("workspace.fanout_done", { count: created.items.length }));
    });
  };
  return <form onSubmit={submit}>
    <h2>{t("workspace.fanout")}</h2>
    <p>{t("workspace.fanout_hint")}</p>
    {members.map(member => <label key={member.id}><input type="checkbox" checked={picked.includes(member.id)} onChange={() => toggle(member.id)} />{member.name}</label>)}
    <textarea aria-label={t("workspace.task_prompt")} value={prompt} required onChange={event => setPrompt(event.target.value)} />
    <button disabled={busy || picked.length === 0}>{t("workspace.fanout_go")}</button>
    {result && <p>{result}</p>}
  </form>;
}
