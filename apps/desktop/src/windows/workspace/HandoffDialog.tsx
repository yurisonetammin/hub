import { useEffect, useState, type FormEvent } from "react";
import { useI18n } from "../../i18n";
import { workbenchAction } from "./workspaceApi";

interface EngineRow { id: string; label: string }

export function HandoffDialog({ room, chat, busy, onDone }: {
  room: string;
  chat: string;
  busy: boolean;
  onDone: (created?: string) => void;
}) {
  const { t } = useI18n();
  const [engines, setEngines] = useState<EngineRow[]>([]);
  const [engine, setEngine] = useState("claude-code");
  const [model, setModel] = useState("");
  useEffect(() => {
    void workbenchAction<{ engines: EngineRow[] }>({ kind: "engines" }).then(result => {
      setEngines(result.engines);
      const next = result.engines.find(item => item.id !== "codex") ?? result.engines[0];
      if (next) setEngine(next.id);
    }).catch(() => {});
  }, []);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    void workbenchAction<{ chat: string }>({ kind: "handoff", room, chat, target_engine: engine, target_model: model || null })
      .then(result => onDone(result.chat));
  };
  return <form className="wb-stage-form" onSubmit={submit}>
    <strong>{t("workspace.handoff")}</strong>
    <select aria-label={t("workspace.handoff_engine")} value={engine} onChange={event => setEngine(event.target.value)}>
      {engines.map(item => <option key={item.id} value={item.id}>{item.label}</option>)}
    </select>
    <input aria-label={t("workspace.handoff_model")} value={model} placeholder={t("workspace.handoff_model")} onChange={event => setModel(event.target.value)} />
    <button disabled={busy}>{t("workspace.handoff_go")}</button>
    <button type="button" onClick={() => onDone()}>{t("workspace.done")}</button>
  </form>;
}
