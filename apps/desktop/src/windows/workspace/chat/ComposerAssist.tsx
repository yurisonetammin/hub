import { useEffect, useState, type ClipboardEvent } from "react";
import { useI18n } from "../../../i18n";
import { attachDraftFiles, clearStashedImages, rememberCaret, removeDraftImage, setComposing, workbenchAction } from "../workspaceApi";

const COMMANDS = ["review", "handoff", "worktree", "clear"] as const;

export function ComposerAssist({ room, value, disabled, label, images, storageKey, onChange, onCommand }: {
  room: string;
  value: string;
  disabled: boolean;
  label: string;
  images: string[];
  storageKey: string;
  onChange: (value: string) => void;
  onCommand?: (command: string) => void;
}) {
  const { t } = useI18n();
  const [hits, setHits] = useState<string[]>([]);
  const [skills, setSkills] = useState<{ id: string; name: string; description?: string }[]>([]);
  const at = value.match(/(?:^|\s)@([^\s]*)$/);
  const slash = value.match(/(?:^|\s)\/([^\s]*)$/);
  const query = (at?.[1] ?? "").toLowerCase();
  const slashQuery = (slash?.[1] ?? "").toLowerCase();

  useEffect(() => {
    if (!at || query.length < 1 || !room) { setHits([]); return; }
    let live = true;
    void workbenchAction<{ hits: string[] }>({ kind: "files", action: { kind: "search", room, query } })
      .then(result => { if (live) setHits(result.hits ?? []); })
      .catch(() => { if (live) setHits([]); });
    return () => { live = false; };
  }, [room, query, Boolean(at)]);

  useEffect(() => {
    if (!slash || !room) return;
    let live = true;
    void workbenchAction<{ id: string; name: string; description?: string; enabled: boolean }[]>({ kind: "skills", action: { kind: "list", room } })
      .then(rows => { if (live) setSkills(rows.filter(row => row.enabled)); })
      .catch(() => { if (live) setSkills([]); });
    return () => { live = false; };
  }, [room, Boolean(slash)]);

  const replaceToken = (token: string, next: string) => {
    const index = value.lastIndexOf(token);
    onChange(index < 0 ? `${value}${next}` : `${value.slice(0, index)}${next}`);
  };
  const paste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const files = [...event.clipboardData.files].filter(file => file.type.startsWith("image/"));
    if (!files.length) return;
    event.preventDefault();
    attachDraftFiles(storageKey, files);
  };
  const commands = [
    ...COMMANDS.filter(command => command.startsWith(slashQuery)).map(command => ({ id: command, label: t(`workspace.slash_${command}`) })),
    ...skills.filter(skill => skill.name.toLowerCase().includes(slashQuery)).map(skill => ({ id: skill.name, label: `/${skill.name}` })),
  ];

  return <div className="wb-assist">
    {at && hits.length > 0 && <div className="wb-menu" role="listbox">
      {hits.map(hit => <button type="button" key={hit} onClick={() => replaceToken(`@${at[1]}`, `@${hit} `)}>{hit}</button>)}
    </div>}
    {slash && <div className="wb-menu" role="listbox">
      {commands.map(command => <button type="button" key={command.id} onClick={() => {
        const skill = skills.find(item => item.name === command.id);
        if (command.id === "clear") { onChange(""); clearStashedImages(storageKey); }
        else if (skill) {
          const token = "/" + slash[1];
          void workbenchAction<{markdown: string}>({ kind: "skills", action: { kind: "read", room, id: skill.id } })
            .then(result => replaceToken(token, "\n" + result.markdown + "\n"))
            .catch(() => replaceToken(token, "\n" + skill.name + ": " + (skill.description ?? "") + "\n"));
          return;
        }
        else replaceToken(`/${slash[1]}`, "");
        window.dispatchEvent(new CustomEvent("agent-hud-slash", { detail: command.id }));
        onCommand?.(command.id);
      }}>{command.label}</button>)}
    </div>}
    <textarea aria-label={label} placeholder={label} value={value} disabled={disabled} maxLength={24000}
      onChange={event => onChange(event.target.value)} onPaste={paste}
      onSelect={event => rememberCaret(storageKey, event.currentTarget.selectionStart ?? value.length, event.currentTarget.selectionEnd ?? value.length)}
      onBlur={event => rememberCaret(storageKey, event.currentTarget.selectionStart ?? value.length, event.currentTarget.selectionEnd ?? value.length)}
      onCompositionStart={() => setComposing(storageKey, true)}
      onCompositionEnd={() => setComposing(storageKey, false)} />
    {images.length > 0 && <div className="wb-draft-images">{images.map((url, index) => <button type="button" key={`${index}:${url.slice(0, 24)}`} onClick={() => removeDraftImage(storageKey, url)}>{t("workspace.image_attached")} {index + 1}</button>)}</div>}
  </div>;
}
