import { useState } from "react";
import { useI18n } from "../../../i18n";
import { stageAction } from "../workspaceApi";

interface Job { id: string; kind: "image" | "video"; prompt: string; aspect: string; state: string; detail?: string }

export function MediaGallery({ room, jobs, busy, run }: {
  room: string;
  jobs: Job[];
  busy: boolean;
  run: (job: () => Promise<void>) => void;
}) {
  const { t } = useI18n();
  const [preview, setPreview] = useState<{ id: string; src: string }>();
  const [path, setPath] = useState("public/assets/hero.png");
  const [notice, setNotice] = useState("");
  const importFile = (file: File) => {
    const reader = new FileReader();
    reader.onload = () => {
      const value = String(reader.result ?? "");
      const data = value.includes(",") ? value.split(",")[1] : value;
      void run(async () => {
        await stageAction("media", "import_reference", { data_base64: data });
        setNotice(t("workspace.media_imported"));
      });
    };
    reader.readAsDataURL(file);
  };
  return <div className="wb-gallery">
    <div className="wb-stage-bar">
      <strong>{t("workspace.media_gallery")}</strong>
      <label className="wb-subtle">{t("workspace.media_import")}<input type="file" accept="image/png,image/jpeg,image/webp" hidden onChange={event => { const file = event.target.files?.[0]; if (file) importFile(file); }} /></label>
    </div>
    {notice && <p>{notice}</p>}
    <div className="wb-grid">
      {jobs.map(job => <article key={job.id} className="wb-card">
        <strong>{t(`workspace.media_${job.kind}`)} · {job.aspect}</strong>
        <span className="wb-status" data-status={job.state}>{t(`workspace.media_state_${job.state}`)}</span>
        <p>{job.prompt}</p>
        {preview?.id === job.id && job.kind === "image" && <img src={preview.src} alt="" />}
        {job.state === "completed" && job.kind === "image" && <button type="button" disabled={busy} onClick={() => void run(async () => {
          setPreview({ id: job.id, src: await stageAction("media", "preview", { job: job.id }) });
        })}>{t("workspace.media_preview")}</button>}
        {job.state === "completed" && job.kind === "video" && <button type="button" disabled={busy} onClick={() => void run(() => stageAction("media", "open", { job: job.id }))}>{t("workspace.media_open")}</button>}
        {job.state === "completed" && <form onSubmit={event => {
          event.preventDefault();
          void run(async () => { await stageAction("media", "export_to_project", { room, job: job.id, relative_path: path }); setNotice(path); });
        }}>
          <input aria-label={t("workspace.media_export_path")} value={path} onChange={event => setPath(event.target.value)} />
          <button disabled={busy}>{t("workspace.media_export")}</button>
        </form>}
      </article>)}
    </div>
  </div>;
}
