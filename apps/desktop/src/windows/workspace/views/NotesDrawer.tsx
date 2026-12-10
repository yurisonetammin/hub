import { useEffect, useState, type FormEvent } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

interface Note { id: string; key: string; title: string; content: string; author: string }

export function NotesDrawer({ room, busy, run }: { room: string; busy: boolean; run: (job: () => Promise<void>) => void }) {
  const { t } = useI18n();
  const [notes, setNotes] = useState<Note[]>([]);
  const [key, setKey] = useState("architecture");
  const [title, setTitle] = useState("");
  const [content, setContent] = useState("");
  const load = () => workbenchAction<Note[]>({ kind: "board", action: { kind: "notes", room } }).then(setNotes);
  useEffect(() => { void load().catch(() => {}); }, [room]);
  const save = (event: FormEvent) => {
    event.preventDefault();
    void run(async () => setNotes(await workbenchAction({ kind: "board", action: { kind: "save_note", room, key, title, content } })));
  };
  return <div>
    <h2>{t("workspace.notes")}</h2>
    {notes.map(note => <article key={note.id} className="wb-entry"><strong>{note.title}</strong><small>{note.key} · {note.author}</small><p>{note.content}</p></article>)}
    <form className="wb-stage-form" onSubmit={save}>
      <input aria-label={t("workspace.note_key")} value={key} required onChange={event => setKey(event.target.value)} />
      <input aria-label={t("workspace.note_title")} value={title} required onChange={event => setTitle(event.target.value)} />
      <textarea aria-label={t("workspace.note_body")} value={content} required onChange={event => setContent(event.target.value)} />
      <button disabled={busy}>{t("workspace.note_save")}</button>
    </form>
  </div>;
}
