import { ArrowUp, Paperclip, Square } from "lucide-react";
import { useRef, type ChangeEvent, type FormEvent } from "react";
import { useI18n } from "../../../i18n";
import { engineModels } from "../layout/engineMeta";
import { ComposerAssist } from "./ComposerAssist";

export function UnifiedComposer({ room, engine, engineLabel, model, reasoning, sandbox, running, busy, value, images, storageKey, onChange, onPrefs, onCommand, onSend, onStop, onSteer, onQueue }: {
  room: string;
  engine: string;
  engineLabel: string;
  model?: string | null;
  reasoning?: string | null;
  sandbox?: string | null;
  running: boolean;
  busy: boolean;
  value: string;
  images: { current: string[] };
  storageKey: string;
  onChange: (next: string) => void;
  onPrefs: (next: { model?: string; reasoning?: string; sandbox?: string; approval?: string }) => void;
  onCommand: (command: string) => void;
  onSend: (event: FormEvent) => void;
  onStop: () => void;
  onSteer: () => void;
  onQueue: () => void;
}) {
  const { t } = useI18n();
  const picker = useRef<HTMLInputElement>(null);
  const models = engineModels(engine);
  const hasPayload = Boolean(value.trim() || images.current.length > 0);
  const onPickFiles = (event: ChangeEvent<HTMLInputElement>) => {
    const files = [...(event.target.files ?? [])].filter(file => file.type.startsWith("image/"));
    for (const file of files.slice(0, Math.max(0, 4 - images.current.length))) {
      const reader = new FileReader();
      reader.onload = () => {
        if (typeof reader.result === "string") {
          window.dispatchEvent(new CustomEvent("agent-hud-image", { detail: reader.result }));
          if (!value.trim()) onChange(" ");
        }
      };
      reader.readAsDataURL(file);
    }
    event.target.value = "";
  };

  return <div className="wb-composer-dock">
    <form className="wb-composer-card" onSubmit={running ? event => event.preventDefault() : onSend}>
      <ComposerAssist room={room} value={value} disabled={busy} label={t("workspace.reply_placeholder", { engine: engineLabel })}
        images={images} storageKey={storageKey} onChange={onChange} onCommand={onCommand} />
      <input ref={picker} type="file" accept="image/png,image/jpeg,image/webp" multiple className="wb-hidden-file" onChange={onPickFiles} />
      <div className="wb-composer-bar">
        <div className="wb-composer-controls">
          <button type="button" className="wb-icon-btn" title={t("workspace.attach_image")} aria-label={t("workspace.attach_image")}
            disabled={busy} onClick={() => picker.current?.click()}>
            <Paperclip size={14} />
          </button>
          <select className="wb-composer-select" aria-label={t("workspace.model")} disabled={busy} value={model ?? ""}
            onChange={event => onPrefs({ model: event.target.value })}>
            {models.map(item => <option key={item.id || "default"} value={item.id}>{item.label}</option>)}
            {model && !models.some(item => item.id === model) && <option value={model}>{model}</option>}
          </select>
          <select className="wb-composer-select" aria-label={t("workspace.reasoning")} disabled={busy} value={reasoning ?? ""}
            onChange={event => onPrefs({ reasoning: event.target.value })}>
            <option value="">{t("workspace.effort_default")}</option>
            <option value="low">{t("workspace.effort_low")}</option>
            <option value="medium">{t("workspace.effort_medium")}</option>
            <option value="high">{t("workspace.effort_high")}</option>
          </select>
          <select className="wb-composer-select" aria-label={t("workspace.sandbox")} disabled={busy} value={sandbox ?? "workspace-write"}
            onChange={event => onPrefs({ sandbox: event.target.value })}>
            <option value="workspace-write">{t("workspace.perm_default")}</option>
            <option value="read-only">{t("workspace.perm_readonly")}</option>
            <option value="danger-full-access">{t("workspace.perm_full")}</option>
          </select>
        </div>
        <div className="wb-composer-actions">
          {running && <>
            <button type="button" className="wb-subtle" disabled={busy || !value.trim()} onClick={onSteer}>{t("workspace.steer")}</button>
            <button type="button" className="wb-subtle" disabled={busy || !value.trim()} onClick={onQueue}>{t("workspace.queue")}</button>
            <button type="button" className="wb-btn-deny" disabled={busy} onClick={onStop}><Square size={12} />{t("workspace.managed_stop")}</button>
          </>}
          {!running && <button className="wb-send-circle" aria-label={t("workspace.send")} disabled={busy || !hasPayload}>
            <ArrowUp size={15} />
          </button>}
        </div>
      </div>
    </form>
  </div>;
}
