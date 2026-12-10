import { useState } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

interface Part { file: string; header: string; body: string }
interface Comment { id: string; file: string; line: number; side: string; body: string; resolved: number }
interface DiffResult { parts?: Part[]; truncated?: boolean; hunks?: number }

export function DiffPanel({ room, busy, run }: { room: string; busy: boolean; run: (job: () => Promise<void>) => void }) {
  const { t } = useI18n();
  const [parts, setParts] = useState<Part[]>([]);
  const [file, setFile] = useState("");
  const [comments, setComments] = useState<Comment[]>([]);
  const [line, setLine] = useState("1");
  const [body, setBody] = useState("");
  const [note, setNote] = useState("");
  const [chat, setChat] = useState("");
  const [seq, setSeq] = useState("1");
  const [message, setMessage] = useState("");
  const [title, setTitle] = useState("");
  const files = [...new Set(parts.map(part => part.file))];
  const load = () => void run(async () => {
    const diff = await workbenchAction<DiffResult>({ kind: "diff", action: { kind: "worktree_diff", room, path: "" } });
    setParts(diff.parts ?? []);
    setFile(diff.parts?.[0]?.file ?? "");
    setNote(diff.truncated ? t("workspace.diff_truncated") : "");
    setComments(await workbenchAction<Comment[]>({ kind: "diff", action: { kind: "comments", room } }));
  });
  return <div className="wb-stage">
    <div className="wb-stage-bar"><strong>{t("workspace.diff_title")}</strong><button type="button" disabled={busy} onClick={load}>{t("workspace.refresh")}</button></div>
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      void run(async () => { await workbenchAction({ kind: "checkpoint", action: { kind: "create", room, chat, seq: Number(seq) } }); });
    }}>
      <input aria-label={t("workspace.checkpoint_chat")} value={chat} required onChange={event => setChat(event.target.value)} />
      <input aria-label={t("workspace.checkpoint_seq")} value={seq} onChange={event => setSeq(event.target.value)} />
      <button disabled={busy}>{t("workspace.checkpoint")}</button>
      <button type="button" disabled={busy} onClick={() => void run(async () => { await workbenchAction({ kind: "checkpoint", action: { kind: "restore", room, chat, seq: Number(seq) } }); })}>{t("workspace.checkpoint_restore")}</button>
    </form>
    {note && <div className="wb-info">{note}</div>}
    <div className="wb-split">
      <div>{files.map(name => <button type="button" key={name} aria-pressed={name === file} onClick={() => setFile(name)}>{name}</button>)}</div>
      <div>{parts.filter(part => part.file === file).map(part => <pre key={part.header}><code>{`${part.header}\n${part.body}`}</code></pre>)}</div>
    </div>
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      void run(async () => {
        await workbenchAction({ kind: "diff", action: { kind: "add_comment", room, worktree_path: "", file_path: file, line_num: Number(line), side: "right", body } });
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
      void run(async () => { await workbenchAction({ kind: "diff", action: { kind: "commit", room, path: "", message } }); setMessage(""); });
    }}>
      <input aria-label={t("workspace.commit_message")} value={message} required onChange={event => setMessage(event.target.value)} />
      <button disabled={busy}>{t("workspace.commit")}</button>
      <button type="button" disabled={busy} onClick={() => void run(async () => { await workbenchAction({ kind: "diff", action: { kind: "push", room, path: "" } }); })}>{t("workspace.push")}</button>
    </form>
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      void run(async () => {
        const result = await workbenchAction<{ url?: string }>({ kind: "diff", action: { kind: "create_pr", room, path: "", title, body: message } });
        setNote(result.url || t("workspace.create_pr"));
      });
    }}>
      <input aria-label={t("workspace.pr_title")} value={title} required onChange={event => setTitle(event.target.value)} />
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
