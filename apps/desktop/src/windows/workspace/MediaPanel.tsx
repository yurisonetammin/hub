import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";
import { applyMedia, useEventCursor, type WorkspaceEvent } from "./workspaceEvents";
import { MediaCompose, type MediaJob } from "./media/MediaCompose";
import { useI18n } from "../../i18n";
import { MediaGallery } from "./media/MediaGallery";
import { stageAction } from "./workspaceApi";

interface Snapshot { jobs: MediaJob[]; keyReady: boolean; openaiReady: boolean; limits: {images: number; videos: number}; eventSeq?: number }

export function MediaPanel({room, hasSpecialists, invite, members}: {room: string; hasSpecialists:boolean; invite:()=>void; members: {id:string; name:string; session:string}[]}) {
  const {t} = useI18n();
  const [data, setData] = useState<Snapshot>();
  const [configure, setConfigure] = useState(false);
  const [key, setKey] = useState("");
  const [images, setImages] = useState("20");
  const [videos, setVideos] = useState("4");
  const [credentialProvider, setCredentialProvider] = useState("gemini");
  const [endpoint, setEndpoint] = useState("");
  const [reuse, setReuse] = useState<{job: MediaJob; source: boolean; seq: number}>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const revision = useRef(0);
  const cursor = useEventCursor();
  const dataRef = useRef(data);
  dataRef.current = data;
  const applyLive = (event: WorkspaceEvent) => {
    if (event.type !== "media_updated" || !event.job) return;
    const current = dataRef.current;
    if (!current) return;
    const patched = applyMedia(current.jobs, event);
    if (patched.missing) return;
    const next = { ...current, jobs: patched.jobs };
    dataRef.current = next;
    setData(next);
  };

  useEffect(() => {
    let live = true;
    const refresh = () => {
      const start = revision.current;
      void stageAction<Snapshot>("media", "snapshot", {room}).then(result => {
        if (!live || start !== revision.current) return;
        cursor.noteSnapshot(result.eventSeq, () => setData(result), event => {
          if (event.type !== "media_updated") return;
          setData(current => {
            if (!current) return current;
            const patched = applyMedia(current.jobs, event);
            return patched.missing ? current : { ...current, jobs: patched.jobs };
          });
        });
      }).catch(reason => { if (live && start === revision.current) setError(String(reason)); });
    };
    refresh();
    const events = listen<WorkspaceEvent>("workspace://event", event => {
      if (!live) return;
      const payload = event.payload;
      if (payload.type === "media_updated" && payload.job && dataRef.current && !dataRef.current.jobs.some(job => job.id === payload.job)) {
        refresh();
        return;
      }
      cursor.deliver(payload, applyLive);
    });
    const timer = window.setInterval(() => { if (live && document.hasFocus()) refresh(); }, 30_000);
    return () => {live = false; window.clearInterval(timer); void events.then(off => off()).catch(() => {});};
  }, [room]);

  async function run(job: () => Promise<unknown>) {
    revision.current += 1;
    setError("");
    setBusy(true);
    try {
      await job();
      const next = await stageAction<Snapshot>("media", "snapshot", {room});
      cursor.noteSnapshot(next.eventSeq, () => setData(next), applyLive);
    }
    catch (reason) { setError(String(reason)); }
    finally { revision.current += 1; setBusy(false); }
  }

  const credentialReady = credentialProvider === "openai" ? data?.openaiReady : data?.keyReady;
  return <div className="wb-stage">
    <div className="wb-stage-bar wb-stage-details">
      <div><strong>Gemini</strong><small>{t(data?.keyReady ? "workspace.media_connected" : "workspace.media_disconnected")}</small></div>
      <div><strong>{t("workspace.media_openai_compatible")}</strong><small>{t(data?.openaiReady ? "workspace.media_connected" : "workspace.media_disconnected")}</small></div>
      {!hasSpecialists && <button type="button" disabled={busy} onClick={invite}>{t("workspace.media_invite")}</button>}
      <button type="button" disabled={busy} onClick={() => {
        if (data && !configure) { setImages(String(data.limits.images)); setVideos(String(data.limits.videos)); }
        setConfigure(!configure); setKey("");
      }}>{t("workspace.media_settings")}</button>
    </div>
    {configure && <div className="wb-media-settings">
      <form className="wb-stage-form" onSubmit={event => {
        event.preventDefault();
        void run(async () => { await stageAction("media", "set_key", {key, provider: credentialProvider, endpoint: endpoint.trim() || null}); setKey(""); });
      }}>
        <select aria-label={t("workspace.media_provider")} value={credentialProvider} onChange={event => { setCredentialProvider(event.target.value); setKey(""); }}>
          <option value="gemini">Gemini</option><option value="openai">{t("workspace.media_openai_compatible")}</option>
        </select>
        {credentialProvider === "openai" && <input type="url" aria-label={t("workspace.media_endpoint")} value={endpoint} placeholder="https://api.openai.com/v1" onChange={event => setEndpoint(event.target.value)} />}
        <input type="password" value={key} autoComplete="off" spellCheck={false} required placeholder={t("workspace.media_api_key")} aria-label={t("workspace.media_api_key")} onChange={event => setKey(event.target.value)} />
        <button disabled={busy || !key.trim()}>{t("workspace.media_save")}</button>
        {credentialReady && <button type="button" disabled={busy} onClick={() => void run(() => stageAction("media", "clear_key", {provider: credentialProvider}))}>{t("workspace.media_clear_key")}</button>}
      </form>
      <form className="wb-stage-form" onSubmit={event => {
        event.preventDefault();
        void run(() => stageAction("media", "limits", {images: Number(images), videos: Number(videos)}));
      }}>
        <label>{t("workspace.media_image_limit")}<input type="number" min="0" max="500" step="1" value={images} required onChange={event => setImages(event.target.value)} /></label>
        <label>{t("workspace.media_video_limit")}<input type="number" min="0" max="100" step="1" value={videos} required onChange={event => setVideos(event.target.value)} /></label>
        <button disabled={busy}>{t("workspace.media_save")}</button>
      </form>
    </div>}
    {error && <div className="wb-error" role="alert">{error}</div>}
    <div className="wb-feed">
      <MediaCompose key={reuse?.seq ?? 0} room={room} jobs={data?.jobs ?? []} busy={busy} run={run} reuse={reuse} />
      {data && <MediaGallery room={room} jobs={data.jobs.filter(job => job.state === "completed")} members={members.filter(member => !member.session.startsWith("media:"))}
        busy={busy} run={run} reuse={(job, source) => {
          setReuse(current => ({job,source,seq:(current?.seq ?? 0) + 1}));
          document.querySelector(".wb-media-compose")?.scrollIntoView({block: "nearest"});
        }} />}
      {data?.jobs.filter(job => job.state !== "completed").map(job => <article className="wb-entry" key={job.id}>
        <div className="wb-entry-meta"><strong>{t(`workspace.media_${job.kind}`)} · {job.aspect}</strong>
          {job.origin && <small>{t("workspace.media_agent_draft")}</small>}
          <span className="wb-status" data-status={job.state}>{t(`workspace.media_state_${job.state}`)}</span>
        </div>
        <p>{job.prompt}</p>
        {job.detail && <small>{job.detail}</small>}
        <div className="wb-stage-form wb-media-actions">
          {job.state === "draft" && <button className="wb-primary" disabled={busy || !(job.provider === "openai" ? data.openaiReady : data.keyReady)} onClick={() => void run(() => stageAction("media", "approve", {job: job.id}))}>{t("workspace.media_submit")}</button>}
          {["draft", "queued"].includes(job.state) && <button disabled={busy} onClick={() => void run(() => stageAction("media", "cancel", {job: job.id}))}>{t("workspace.cancel")}</button>}
        </div>
      </article>)}
    </div>
  </div>;
}
