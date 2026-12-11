import { useEffect, useState, type FormEvent } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

interface Proposal { id: string; file: string; title: string; content: string }
interface Listed { core: string; proposals: Proposal[]; shared: boolean; autoInject: boolean }

export function MemoryPanel({ room, busy, run }: { room: string; busy: boolean; run: (job: () => Promise<void>) => void }) {
  const { t } = useI18n();
  const [data, setData] = useState<Listed>({ core: "", proposals: [], shared: true, autoInject: true });
  const [file, setFile] = useState("core.md");
  const [title, setTitle] = useState("");
  const [content, setContent] = useState("");
  const load = () => workbenchAction<Listed>({ kind: "memory", action: { kind: "list", room } }).then(setData);
  useEffect(() => { void load().catch(() => {}); }, [room]);
  const preferences = (shared: boolean, auto_inject: boolean) => run(async () => {
    await workbenchAction({ kind: "memory", action: { kind: "preferences", room, shared, auto_inject } });
    await load();
  });
  const propose = (event: FormEvent) => {
    event.preventDefault();
    void run(async () => { await workbenchAction({ kind: "memory", action: { kind: "propose", room, file, title, content } }); await load(); });
  };
  return <div>
    <h2>{t("workspace.memory")}</h2>
    <label><input type="checkbox" checked={data.shared} disabled={busy} onChange={event => preferences(event.target.checked, data.autoInject)} />{t("workspace.memory_shared")}</label>
    <label><input type="checkbox" checked={data.autoInject} disabled={busy} onChange={event => preferences(data.shared, event.target.checked)} />{t("workspace.memory_auto_inject")}</label>
    <pre className="wb-preview"><code>{data.core || t("workspace.memory_empty")}</code></pre>
    {data.proposals.map(item => <article key={item.id} className="wb-entry">
      <strong>{item.title}</strong><small>{item.file}</small><p>{item.content}</p>
      <button type="button" disabled={busy} onClick={() => void run(async () => { await workbenchAction({ kind: "memory", action: { kind: "accept", id: item.id, accept: true } }); await load(); })}>{t("workspace.memory_accept")}</button>
      <button type="button" disabled={busy} onClick={() => void run(async () => { await workbenchAction({ kind: "memory", action: { kind: "accept", id: item.id, accept: false } }); await load(); })}>{t("workspace.memory_reject")}</button>
    </article>)}
    <form className="wb-stage-form" onSubmit={propose}>
      <input aria-label={t("workspace.memory_file")} value={file} onChange={event => setFile(event.target.value)} />
      <input aria-label={t("workspace.note_title")} value={title} required onChange={event => setTitle(event.target.value)} />
      <textarea aria-label={t("workspace.note_body")} value={content} required onChange={event => setContent(event.target.value)} />
      <button disabled={busy}>{t("workspace.memory_propose")}</button>
    </form>
  </div>;
}
