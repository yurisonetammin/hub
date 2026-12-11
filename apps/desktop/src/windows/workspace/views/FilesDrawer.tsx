import { useEffect, useState } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

interface Entry { name: string; dir: boolean }

export function FilesDrawer({ room, busy, run, onInsert }: {
  room: string;
  busy: boolean;
  run: (job: () => Promise<void>) => void;
  onInsert: (path: string) => void;
}) {
  const { t } = useI18n();
  const [path, setPath] = useState("");
  const [entries, setEntries] = useState<Entry[]>([]);
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<string[]>([]);
  const [text, setText] = useState("");
  const [preview, setPreview] = useState("");
  const load = (next: string) => void run(async () => {
    const result = await workbenchAction<{ entries: Entry[] }>({ kind: "files", action: { kind: "tree", room, path: next } });
    setPath(next);
    setEntries(result.entries);
    setText("");
    setPreview("");
  });
  useEffect(() => { load(""); }, [room]);
  return <div className="wb-stage">
    <div className="wb-stage-bar"><strong>{t("workspace.files_title")}</strong><small>{path || "/"}</small>
      {path && <button type="button" onClick={() => load(path.split("/").slice(0, -1).join("/"))}>{t("workspace.files_up")}</button>}
    </div>
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      void run(async () => {
        const result = await workbenchAction<{ hits: string[] }>({ kind: "files", action: { kind: "search", room, query } });
        setHits(result.hits);
      });
    }}>
      <input aria-label={t("workspace.files_search")} value={query} onChange={event => setQuery(event.target.value)} />
      <button disabled={busy}>{t("workspace.files_search")}</button>
    </form>
    {entries.map(entry => <button type="button" key={entry.name} disabled={busy} onClick={() => {
      const next = path ? `${path}/${entry.name}` : entry.name;
      if (entry.dir) load(next);
      else void run(async () => {
        const result = await workbenchAction<{ text: string }>({ kind: "files", action: { kind: "read", room, path: next } });
        setText(result.text);
        setPreview(next);
      });
    }}>{entry.dir ? `${entry.name}/` : entry.name}</button>)}
    {hits.map(hit => <button type="button" key={hit} onClick={() => onInsert(`@${hit}`)}>{hit}</button>)}
    {text && preview && <button type="button" onClick={() => onInsert(preview)}>{t("workspace.files_insert")}</button>}
    {text && <pre className="wb-preview"><code>{text.slice(0, 12000)}</code></pre>}
  </div>;
}
