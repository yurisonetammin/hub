import { useEffect, useState, type FormEvent } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

interface Candidate { id: string; name: string; status: string; worktree?: string | null; summary?: string; cost?: number; tokens?: number; diff?: string; stat?: string; active?: number }
interface Competition { id: string; prompt: string; winner?: string; branch?: string; items: Candidate[] }

export function FanoutForm({ room, members, busy, run }: {
  room: string;
  members: { id: string; name: string }[];
  busy: boolean;
  run: (job: () => Promise<void>) => void;
}) {
  const { t } = useI18n();
  const [prompt, setPrompt] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const [groups, setGroups] = useState<Competition[]>([]);
  const call = <T,>(kind: string, fields = {}) => workbenchAction<T>({ kind: "board", action: {kind, room, ...fields} });
  const load = () => call<{groups: Competition[]}>("compare").then(result => setGroups(result.groups));
  useEffect(() => { void load().catch(() => {}); }, [room]);
  const [result, setResult] = useState("");
  const toggle = (id: string) => setPicked(current => current.includes(id) ? current.filter(item => item !== id) : [...current, id]);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    void run(async () => {
      const created = await workbenchAction<{ group: string; items: { worktree?: string | null }[] }>({ kind: "board", action: { kind: "fanout", room, prompt, members: picked } });
      setResult(t("workspace.fanout_done", { count: created.items.length }));
      await load();
    });
  };
  return <div><form className="wb-stage-form" onSubmit={submit}>
    <h2>{t("workspace.fanout")}</h2>
    <p>{t("workspace.fanout_hint")}</p>
    {members.map(member => <label key={member.id}><input type="checkbox" checked={picked.includes(member.id)} onChange={() => toggle(member.id)} />{member.name}</label>)}
    <textarea aria-label={t("workspace.task_prompt")} value={prompt} required onChange={event => setPrompt(event.target.value)} />
    <button disabled={busy || picked.length < 2}>{t("workspace.fanout_go")}</button>
    {result && <p>{result}</p>}
  </form>
    <button type="button" onClick={() => run(load)} disabled={busy}>{t("workspace.refresh")}</button>
    {groups.map(group => {
      const ready = group.items.every(item => !item.active && ["completed", "failed", "cancelled", "closed"].includes(item.status));
      return <section key={group.id} className="wb-entry">
        <strong>{group.prompt}</strong> <small>{group.branch}</small>
        {group.winner && group.items.some(item => item.id !== group.winner && item.worktree) && <button type="button" disabled={busy} onClick={() => run(async () => {
          await call("cleanup", {group: group.id}); await load();
        })}>{t("workspace.fanout_cleanup")}</button>}
        <div className="wb-fanout-compare">{group.items.map(item => <article key={item.id} className="wb-entry">
          <strong>{item.name}</strong> <small>{t("workspace.status_" + item.status)}</small>
          <p>{item.summary}</p>
          <small>{t("workspace.fanout_usage", {tokens: item.tokens ?? "—", cost: item.cost?.toFixed(4) ?? "—"})}</small>
          {item.stat && <pre>{item.stat}</pre>}
          {item.diff && <details><summary>{t("workspace.diff")}</summary><pre>{item.diff}</pre></details>}
          {group.winner === item.id && <strong>{t("workspace.fanout_winner")}</strong>}
          {group.branch && !group.winner && ready && item.status === "completed" && <button type="button" disabled={busy} onClick={() => run(async () => {
            await call("adopt", {group: group.id, task: item.id}); await load();
          })}>{t("workspace.fanout_adopt")}</button>}
        </article>)}</div>
      </section>;
    })}
  </div>;
}
