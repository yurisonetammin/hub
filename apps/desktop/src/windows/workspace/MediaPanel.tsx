import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";
import { applyMedia, useEventCursor, type WorkspaceEvent } from "./workspaceEvents";
import { ImageIcon, Video } from "lucide-react";
import { useI18n } from "../../i18n";
import { MediaGallery } from "./media/MediaGallery";
import { stageAction } from "./workspaceApi";

type Media = "image" | "video";
interface Job { id: string; kind: Media; prompt: string; aspect: string; state: string; detail?: string; origin?: string }
interface Snapshot { jobs: Job[]; keyReady: boolean; limits: {images: number; videos: number}; eventSeq?: number }

export function MediaPanel({room, hasSpecialists, invite}: {room: string; hasSpecialists:boolean; invite:()=>void}) {
  const {t} = useI18n();
  const [data, setData] = useState<Snapshot>();
  const [configure, setConfigure] = useState(false);
  const [key, setKey] = useState("");
  const [images, setImages] = useState("20");
  const [videos, setVideos] = useState("4");
  const [kind, setKind] = useState<Media>("image");
  const [prompt, setPrompt] = useState("");
  const [aspect, setAspect] = useState("16:9");
  const [source, setSource] = useState("");
  const [preview, setPreview] = useState<{id: string; src: string}>();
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

  const sources = data?.jobs.filter(job => job.kind === "image" && job.state === "completed") ?? [];
  return <div className="wb-stage">
    <div className="wb-stage-bar wb-stage-details">
      <div><strong>Gemini API</strong><small>{t(data?.keyReady ? "workspace.media_connected" : "workspace.media_disconnected")}</small></div>
      {!hasSpecialists && <button type="button" disabled={busy} onClick={invite}>{t("workspace.media_invite")}</button>}
      <button type="button" disabled={busy} onClick={() => {
        if (data && !configure) { setImages(String(data.limits.images)); setVideos(String(data.limits.videos)); }
        setConfigure(!configure); setKey("");
      }}>{t("workspace.media_settings")}</button>
    </div>
    {configure && <div className="wb-media-settings">
      <form className="wb-stage-form" onSubmit={event => {
        event.preventDefault();
        void run(async () => { await stageAction("media", "set_key", {key}); setKey(""); });
      }}>
        <input type="password" value={key} autoComplete="off" spellCheck={false} required placeholder="Gemini API Key" aria-label="Gemini API Key" onChange={event => setKey(event.target.value)} />
        <button disabled={busy || !key.trim()}>{t("workspace.media_save")}</button>
        {data?.keyReady && <button type="button" disabled={busy} onClick={() => void run(() => stageAction("media", "clear_key"))}>{t("workspace.media_clear_key")}</button>}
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
      <form className="wb-media-compose" onSubmit={event => {
        event.preventDefault();
        void run(async () => {
          await stageAction("media", "draft", {room, media: kind, prompt, aspect, source: kind === "video" && source ? source : null});
          setPrompt("");
        });
      }}>
        <div className="wb-stage-form">
          {(["image", "video"] as const).map(item => <button key={item} type="button" aria-pressed={kind === item}
            onClick={() => {setKind(item); if (item === "video" && aspect === "1:1") setAspect("16:9");}}>
            {item === "image" ? <ImageIcon size={16} /> : <Video size={16} />}{t(`workspace.media_${item}`)}
          </button>)}
          <select aria-label={t("workspace.media_aspect")} value={aspect} onChange={event => setAspect(event.target.value)}>
            {(kind === "image" ? ["16:9", "9:16", "1:1"] : ["16:9", "9:16"]).map(ratio => <option key={ratio}>{ratio}</option>)}
          </select>
          {kind === "video" && <select aria-label={t("workspace.media_source")} value={source} onChange={event => setSource(event.target.value)}>
            <option value="">{t("workspace.media_source")}</option>
            {sources.map(job => <option key={job.id} value={job.id}>{job.prompt.slice(0, 80)}</option>)}
          </select>}
        </div>
        <textarea aria-label={t("workspace.media_prompt")} placeholder={t("workspace.media_prompt")} rows={3} value={prompt} maxLength={10000}
          onChange={event => setPrompt(event.target.value)} required />
        <button className="wb-primary" disabled={busy || !prompt.trim()}>{t("workspace.media_create_draft")}</button>
      </form>
      {data && <MediaGallery room={room} jobs={data.jobs} busy={busy} run={job => run(job)} />}
      {data?.jobs.map(job => <article className="wb-entry" key={job.id}>
        <div className="wb-entry-meta"><strong>{t(`workspace.media_${job.kind}`)} · {job.aspect}</strong>
          {job.origin && <small>{t("workspace.media_agent_draft")}</small>}
          <span className="wb-status" data-status={job.state}>{t(`workspace.media_state_${job.state}`)}</span>
        </div>
        <p>{job.prompt}</p>
        {job.detail && <small>{job.detail}</small>}
        {preview?.id === job.id && <img className="wb-media-preview" src={preview.src} alt={job.prompt.slice(0, 150)} />}
        <div className="wb-stage-form wb-media-actions">
          {job.state === "draft" && <button className="wb-primary" disabled={busy || !data.keyReady} onClick={() => void run(() => stageAction("media", "approve", {job: job.id}))}>{t("workspace.media_submit")}</button>}
          {["draft", "queued"].includes(job.state) && <button disabled={busy} onClick={() => void run(() => stageAction("media", "cancel", {job: job.id}))}>{t("workspace.cancel")}</button>}
          {job.state === "completed" && <>
            {job.kind === "image" && <button disabled={busy} onClick={() => void run(async () => {
              if (preview?.id === job.id) setPreview(undefined);
              else setPreview({id: job.id, src: await stageAction("media", "preview", {job: job.id})});
            })}>{t(preview?.id === job.id ? "workspace.done" : "workspace.media_preview")}</button>}
            <button disabled={busy} onClick={() => void run(() => stageAction("media", "open", {job: job.id}))}>{t("workspace.media_open")}</button>
            {job.kind === "image" && <button disabled={busy} onClick={() => {
              setKind("video"); setSource(job.id); if (aspect === "1:1") setAspect("16:9");
              document.querySelector(".wb-media-compose")?.scrollIntoView({block: "nearest"});
            }}>{t("workspace.media_use_source")}</button>}
          </>}
        </div>
      </article>)}
    </div>
  </div>;
}
