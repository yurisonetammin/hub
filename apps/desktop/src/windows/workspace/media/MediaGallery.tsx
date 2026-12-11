import { useState } from "react";
import { useI18n } from "../../../i18n";
import { stageAction } from "../workspaceApi";
import type { MediaJob, MediaRunner } from "./MediaCompose";

type Member = {id: string; name: string};

function MediaCard({ job, room, members, busy, run, reuse }: {
  job: MediaJob; room: string; members: Member[]; busy: boolean; run: MediaRunner;
  reuse: (job: MediaJob, source: boolean) => void;
}) {
  const {t} = useI18n();
  const extension = job.kind === "video" ? "mp4" : job.mime === "image/jpeg" ? "jpg" : job.mime === "image/webp" ? "webp" : "png";
  const [path, setPath] = useState("public/assets/" + job.id.slice(0,8) + "." + extension);
  const [target, setTarget] = useState("");
  const [preview, setPreview] = useState("");
  const [notice, setNotice] = useState("");
  const play = () => void run(async () => {
    if (job.kind === "video") {
      const stream = await stageAction<{url: string}>("media", "stream_asset", {job: job.id});
      setPreview(stream.url);
    } else {
      setPreview(await stageAction("media", "preview", {job: job.id}));
    }
  });
  return <article className="wb-card">
    <strong>{t("workspace.media_" + job.kind)} · {job.aspect}</strong>
    {job.model && <small>{job.model}</small>}
    <p>{job.prompt}</p>
    {preview && (job.kind === "image" ? <img className="wb-media-preview" src={preview} alt={job.prompt.slice(0,150)} /> :
      <video className="wb-media-preview" src={preview} controls preload="metadata" />)}
    <div className="wb-stage-form">
      <button type="button" disabled={busy} onClick={() => preview ? setPreview("") : play()}>
        {t(preview ? "workspace.done" : job.kind === "image" ? "workspace.media_preview" : "workspace.media_play")}
      </button>
      <button type="button" disabled={busy} onClick={() => void run(() => stageAction("media", "open", {job: job.id}))}>{t("workspace.media_open")}</button>
      <button type="button" disabled={busy} onClick={() => reuse(job,false)}>{t("workspace.media_reuse_prompt")}</button>
      {job.kind === "image" && <button type="button" disabled={busy} onClick={() => reuse(job,true)}>{t("workspace.media_use_source")}</button>}
    </div>
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      void run(async () => {
        const result = await stageAction<{ path: string; width: number; height: number }>("media", "export_to_project", {
          room,job:job.id,relative_path:path,target_bot:target || null,
        });
        setNotice(result.path + " · " + result.width + " × " + result.height);
      });
    }}>
      <input aria-label={t("workspace.media_export_path")} required value={path} onChange={event => setPath(event.target.value)} />
      <select aria-label={t("workspace.media_notify_member")} value={target} onChange={event => setTarget(event.target.value)}>
        <option value="">{t("workspace.media_notify_member")}</option>
        {members.map(member => <option key={member.id} value={member.id}>{member.name}</option>)}
      </select>
      <button disabled={busy}>{t("workspace.media_export")}</button>
    </form>
    {notice && <p role="status">{notice}</p>}
  </article>;
}

export function MediaGallery({ room, jobs, members, busy, run, reuse }: {
  room: string; jobs: MediaJob[]; members: Member[]; busy: boolean; run: MediaRunner;
  reuse: (job: MediaJob, source: boolean) => void;
}) {
  const { t } = useI18n();
  const batches = new Map<string, MediaJob[]>();
  for (const job of jobs) {
    const key = job.batch ?? job.id;
    const batch = batches.get(key);
    if (batch) batch.push(job);
    else batches.set(key,[job]);
  }
  return <div className="wb-gallery">
    <h2>{t("workspace.media_gallery")}</h2>
    {[...batches.entries()].map(([id, batch]) => <div className="wb-grid" key={id}>
      {batch.map(job => <MediaCard key={job.id} job={job} room={room} members={members} busy={busy} run={run} reuse={reuse} />)}
    </div>)}
  </div>;
}
