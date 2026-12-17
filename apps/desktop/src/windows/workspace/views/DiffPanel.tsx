import { useEffect, useState } from "react";
import { useI18n } from "../../../i18n";
import { stageAction, workbenchAction } from "../workspaceApi";

interface Part { file: string; header: string; body: string }
interface Comment { id: string; file: string; line: number; side: string; body: string; resolved: number }
interface DiffResult { parts?: Part[]; truncated?: boolean; hunks?: number }
interface Tree { path: string; branch: string | null }
interface Chat { id: string; name: string }
interface Mark { seq: number }

export function DiffPanel({ room, busy, run }: { room: string; busy: boolean; run: (job: () => Promise<void>) => void }) {
  const { t } = useI18n();
  const [parts, setParts] = useState<Part[]>([]);
  const [file, setFile] = useState("");
  const [comments, setComments] = useState<Comment[]>([]);
  const [line, setLine] = useState("1");
  const [body, setBody] = useState("");
  const [note, setNote] = useState("");
  const [chat, setChat] = useState("");
  const [seq, setSeq] = useState("");
  const [message, setMessage] = useState("");
  const [title, setTitle] = useState("");
  const [prBody, setPrBody] = useState("");
  const [path, setPath] = useState("");
  const [trees, setTrees] = useState<Tree[]>([]);
  const [chats, setChats] = useState<Chat[]>([]);
  const [marks, setMarks] = useState<Mark[]>([]);
  const [preview, setPreview] = useState<{ digest: string; baseline: string; impact: string[]; renames?: [string, string][]; conflicts: string[] } | null>(null);
  const files = [...new Set(parts.map(part => part.file))];
  useEffect(() => {
    void workbenchAction<Tree[]>({ kind: "worktrees", room }).then(setTrees).catch(() => setTrees([]));
    void stageAction<Chat[]>("managed", "list", { room }).then(rows => { setChats(rows); setChat(current => current || rows[0]?.id || ""); }).catch(() => setChats([]));
  }, [room]);
  useEffect(() => {
    if (!chat) { setMarks([]); return; }
    void workbenchAction<Mark[]>({ kind: "checkpoint", action: { kind: "list", room, chat } }).then(rows => {
      setMarks(rows);
      setSeq(current => current || String(rows.at(-1)?.seq ?? ""));
    }).catch(() => setMarks([]));
  }, [room, chat]);
  const load = () => void run(async () => {
    const diff = await workbenchAction<DiffResult>({ kind: "diff", action: { kind: "worktree_diff", room, path } });
    setParts(diff.parts ?? []);
    setFile(diff.parts?.[0]?.file ?? "");
    setNote(diff.truncated ? t("workspace.diff_truncated") : "");
    setComments(await workbenchAction<Comment[]>({ kind: "diff", action: { kind: "comments", room } }));
  });
  const nextSeq = (marks.at(-1)?.seq ?? 0) + 1;
  return <div className="wb-stage">
    <div className="wb-stage-bar"><strong>{t("workspace.diff_title")}</strong>
      <select aria-label={t("workspace.worktree_pick")} value={path} onChange={event => setPath(event.target.value)}>
        <option value="">{t("workspace.worktree_root")}</option>
        {trees.map(tree => <option key={tree.path} value={tree.path}>{tree.branch ?? tree.path}</option>)}
      </select>
      <button type="button" disabled={busy} onClick={load}>{t("workspace.refresh")}</button>
    </div>
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      void run(async () => {
        await workbenchAction({ kind: "checkpoint", action: { kind: "create", room, chat, seq: nextSeq } });
        setMarks(await workbenchAction({ kind: "checkpoint", action: { kind: "list", room, chat } }));
      });
    }}>
      <select aria-label={t("workspace.checkpoint_chat")} value={chat} required onChange={event => { setChat(event.target.value); setSeq(""); setPreview(null); }}>
        <option value="">{t("workspace.checkpoint_chat")}</option>
        {chats.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
      </select>
      <select aria-label={t("workspace.checkpoint_seq")} value={seq} onChange={event => { setSeq(event.target.value); setPreview(null); }}>
        <option value="">{t("workspace.checkpoint_pick")}</option>
        {marks.map(mark => <option key={mark.seq} value={mark.seq}>{mark.seq}</option>)}
      </select>
      <button disabled={busy || !chat}>{t("workspace.checkpoint")}</button>
      <button type="button" disabled={busy || !chat || !seq} onClick={() => void run(async () => {
        setPreview(await workbenchAction({ kind: "checkpoint", action: { kind: "preview", room, chat, seq: Number(seq) } }));
      })}>{t("workspace.checkpoint_preview")}</button>
      <button type="button" disabled={busy || !preview || preview.conflicts.length > 0} onClick={() => void run(async () => {
        if (!preview) return;
        await workbenchAction({ kind: "checkpoint", action: { kind: "restore", room, chat, seq: Number(seq), preview: preview.digest, baseline: preview.baseline } });
        setPreview(null);
      })}>{t("workspace.checkpoint_confirm")}</button>
      <button type="button" disabled={!preview} onClick={() => setPreview(null)}>{t("workspace.checkpoint_cancel")}</button>
      {preview && <div className="wb-info">{preview.conflicts.length ? preview.conflicts.join(" · ") : preview.impact.map(path => { const pair = preview.renames?.find(([from]) => from === path); return pair ? pair.join(" → ") : path; }).join(" · ") || t("workspace.checkpoint_pick")}</div>}
    </form>
    {note && <div className="wb-info">{note}</div>}
    <div className="wb-split">
      <div>{files.map(name => <button type="button" key={name} aria-pressed={name === file} onClick={() => setFile(name)}>{name}</button>)}</div>
      <div>{parts.filter(part => part.file === file).map(part => <pre key={part.header}><code>{`${part.header}\n${part.body}`}</code></pre>)}</div>
    </div>
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      void run(async () => {
        await workbenchAction({ kind: "diff", action: { kind: "add_comment", room, worktree_path: path, file_path: file, line_num: Number(line), side: "right", body } });
        setBody("");
        setComments(await workbenchAction<Comment[]>({ kind: "diff", action: { kind: "comments", room } }));
      });
    }}>
      <input aria-label={t("workspace.diff_line")} value={line} onChange={event => setLine(event.target.value)} />
      <input aria-label={t("workspace.diff_comment")} value={body} required onChange={event => setBody(event.target.value)} />
      <button disabled={busy || !file}>{t("workspace.diff_comment")}</button>
    </form>
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      void run(async () => { await workbenchAction({ kind: "diff", action: { kind: "commit", room, path, message } }); setMessage(""); });
    }}>
      <input aria-label={t("workspace.commit_message")} value={message} required onChange={event => setMessage(event.target.value)} />
      <button disabled={busy}>{t("workspace.commit")}</button>
      <button type="button" disabled={busy} onClick={() => void run(async () => { await workbenchAction({ kind: "diff", action: { kind: "push", room, path } }); })}>{t("workspace.push")}</button>
    </form>
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      void run(async () => {
        const result = await workbenchAction<{ url?: string }>({ kind: "diff", action: { kind: "create_pr", room, path, title, body: prBody } });
        setNote(result.url || t("workspace.create_pr"));
      });
    }}>
      <input aria-label={t("workspace.pr_title")} value={title} required onChange={event => setTitle(event.target.value)} />
      <textarea aria-label={t("workspace.pr_body")} value={prBody} onChange={event => setPrBody(event.target.value)} />
      <button disabled={busy}>{t("workspace.create_pr")}</button>
      <button type="button" disabled={busy || !chat} onClick={() => void run(async () => { await workbenchAction({ kind: "diff", action: { kind: "send_comments_to_chat", room, chat } }); })}>{t("workspace.send_comments")}</button>
    </form>
    {comments.map(comment => <article key={comment.id} className="wb-entry">
      <p>{comment.file}:{comment.line} {comment.body}</p>
      {comment.resolved !== 1 && <button type="button" disabled={busy} onClick={() => void run(async () => {
        await workbenchAction({ kind: "diff", action: { kind: "resolve_comment", id: comment.id } });
        setComments(await workbenchAction<Comment[]>({ kind: "diff", action: { kind: "comments", room } }));
      })}>{t("workspace.diff_resolve")}</button>}
    </article>)}
  </div>;
}
