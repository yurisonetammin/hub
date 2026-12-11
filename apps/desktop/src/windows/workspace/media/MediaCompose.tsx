import { useState } from "react";
import { ImageIcon, Video } from "lucide-react";
import { useI18n } from "../../../i18n";
import { stageAction } from "../workspaceApi";

export interface MediaJob { id: string; kind: "image" | "video"; prompt: string; aspect: string; state: string; detail?: string; origin?: string; provider?: string; model?: string; batch?: string; mime?: string }
export type MediaRunner = (job: () => Promise<unknown>) => Promise<void>;

export function MediaCompose({room, jobs, busy, run, reuse}: {
  room: string; jobs: MediaJob[]; busy: boolean; run: MediaRunner; reuse?: { job: MediaJob; source: boolean };
}) {
  const {t} = useI18n();
  const [kind, setKind] = useState<MediaJob["kind"]>(reuse?.source ? "video" : reuse?.job.kind ?? "image");
  const [prompt, setPrompt] = useState(reuse?.source ? "" : reuse?.job.prompt ?? "");
  const [aspect, setAspect] = useState(reuse?.source ? "16:9" : reuse?.job.aspect ?? "16:9");
  const [source, setSource] = useState(reuse?.source ? reuse.job.id : "");
  const [reference, setReference] = useState<{ name: string; path: string }>();
  const [provider, setProvider] = useState(reuse?.source ? "gemini" : reuse?.job.provider ?? "gemini");
  const [model, setModel] = useState(reuse?.source ? "" : reuse?.job.model ?? "");
  const [resolution, setResolution] = useState("");
  const [duration, setDuration] = useState(5);
  const [count, setCount] = useState(1);
  const importFile = (file?: File) => {
    if (!file || busy) return;
    void run(async () => {
      if (file.size > 8 * 1024 * 1024) throw new Error(t("workspace.media_reference_size"));
      const data = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
        reader.onerror = reject;
        reader.readAsDataURL(file);
      });
      const result = await stageAction<{ path: string }>("media", "import_reference", {data_base64: data});
      setReference({path: result.path, name: file.name});
      setSource("");
    });
  };
  return <form className="wb-media-compose" onDrop={event => {
    if (!event.dataTransfer.files.length) return;
    event.preventDefault(); importFile(event.dataTransfer.files[0]);
  }} onDragOver={event => { if (event.dataTransfer.types.includes("Files")) event.preventDefault(); }} onPaste={event => {
    const file = [...event.clipboardData.files].find(file => file.type.startsWith("image/"));
    if (file) { event.preventDefault(); importFile(file); }
  }} onSubmit={event => {
    event.preventDefault();
    void run(async () => {
      await stageAction("media", "draft", {room, media: kind, prompt, aspect, source: source || null,
        source_path: reference?.path, provider, model, resolution: resolution || null,
        duration: kind === "video" ? duration : null, count: kind === "image" ? count : 1});
      setPrompt("");
    });
  }}>
    <div className="wb-stage-form">
      {(["image", "video"] as const).map(item => <button key={item} type="button" aria-pressed={kind === item} disabled={busy}
        onClick={() => {
          if (kind === item) return;
          setKind(item); setResolution(""); setModel("");
          if (item === "video") { setProvider("gemini"); if (aspect === "1:1") setAspect("16:9"); }
        }}>{item === "image" ? <ImageIcon size={16} /> : <Video size={16} />}{t("workspace.media_" + item)}</button>)}
      <select aria-label={t("workspace.media_provider")} value={provider} onChange={event => { setProvider(event.target.value); setModel(""); }}>
        <option value="gemini">Gemini</option>
        {kind === "image" && <option value="openai">{t("workspace.media_openai_compatible")}</option>}
      </select>
      <input aria-label={t("workspace.media_model")} value={model} maxLength={100}
        placeholder={provider === "openai" ? "gpt-image-2" : kind === "video" ? "gemini-omni-1.2-flash" : "gemini-nano-banana-3"} onChange={event => setModel(event.target.value)} />
      <select aria-label={t("workspace.media_aspect")} value={aspect} onChange={event => setAspect(event.target.value)}>
        {(kind === "image" ? ["16:9", "9:16", "1:1"] : ["16:9", "9:16"]).map(ratio => <option key={ratio}>{ratio}</option>)}
      </select>
      <label>{t("workspace.media_resolution")}<select value={resolution || (kind === "image" ? "1K" : "720p")} onChange={event => setResolution(event.target.value)}>
        {(kind === "image" ? ["1K", "2K"] : ["720p", "1080p"]).map(size => <option key={size}>{size}</option>)}
      </select></label>
      {kind === "image" ? <label>{t("workspace.media_batch_count")}<input type="number" min={1} max={4} required value={count} onChange={event => setCount(Number(event.target.value))} /></label>
        : <label>{t("workspace.media_duration")}<select value={duration} onChange={event => setDuration(Number(event.target.value))}>
          {[5,8,10].map(seconds => <option key={seconds}>{seconds}</option>)}
        </select></label>}
      <select aria-label={t("workspace.media_source")} value={source} onChange={event => { setSource(event.target.value); setReference(undefined); }}>
        <option value="">{t("workspace.media_source")}</option>
        {jobs.filter(job => job.kind === "image" && job.state === "completed").map(job =>
          <option key={job.id} value={job.id}>{job.prompt.slice(0,80)}</option>)}
      </select>
      <label className="wb-subtle">{t("workspace.media_import")}<input type="file" accept="image/png,image/jpeg,image/webp" disabled={busy}
        onChange={event => { importFile(event.target.files?.[0]); event.target.value = ""; }} /></label>
      {reference && <button type="button" onClick={() => setReference(undefined)}>{reference.name} ×</button>}
    </div>
    <textarea aria-label={t("workspace.media_prompt")} placeholder={t("workspace.media_prompt")} rows={3} value={prompt} maxLength={10000}
      onChange={event => setPrompt(event.target.value)} required />
    <button className="wb-primary" disabled={busy || !prompt.trim()}>{t("workspace.media_create_draft")}</button>
  </form>;
}
