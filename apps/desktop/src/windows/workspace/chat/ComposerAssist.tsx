import { useEffect, useState, type ClipboardEvent } from "react";
import { useI18n } from "../../../i18n";
import { clearStashedImages, loadStashedImages, workbenchAction } from "../workspaceApi";

const COMMANDS = ["review", "handoff", "worktree", "clear"] as const;

export function ComposerAssist({ room, value, disabled, label, images, storageKey, onChange, onCommand }: {
  room: string;
  value: string;
  disabled: boolean;
  label: string;
  images: { current: string[] };
  storageKey: string;
  onChange: (value: string) => void;
  onCommand?: (command: string) => void;
}) {
  const { t } = useI18n();
  const [hits, setHits] = useState<string[]>([]);
  const [skills, setSkills] = useState<{ id: string; name: string; description?: string }[]>([]);
  const [count, setCount] = useState(0);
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

  useEffect(() => {
    const saved = loadStashedImages(storageKey);
    if (saved.length) { images.current = saved; setCount(saved.length); }
  }, [storageKey, images]);

  useEffect(() => { setCount(images.current.length); }, [value, images]);

  useEffect(() => {
    const onImages = (event: Event) => {
      const next = (event as CustomEvent<{ images?: string[] }>).detail?.images ?? [];
      images.current = next.slice(0, 4);
      setCount(images.current.length);
    };
    window.addEventListener("agent-hud-images", onImages);
    return () => window.removeEventListener("agent-hud-images", onImages);
  }, [images]);

  useEffect(() => {
    const onImage = (event: Event) => {
      const detail = (event as CustomEvent<string>).detail;
      if (!detail) return;
      const url = detail.startsWith("data:") ? detail : `data:image/png;base64,${detail}`;
      images.current = [...images.current, url].slice(0, 4);
      setCount(images.current.length);
    };
    window.addEventListener("agent-hud-image", onImage);
    return () => window.removeEventListener("agent-hud-image", onImage);
  }, [images]);

  const replaceToken = (token: string, next: string) => {
    const index = value.lastIndexOf(token);
    onChange(index < 0 ? `${value}${next}` : `${value.slice(0, index)}${next}`);
  };
  const paste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const files = [...event.clipboardData.files].filter(file => file.type.startsWith("image/"));
    if (!files.length) return;
    event.preventDefault();
    for (const file of files.slice(0, 4 - images.current.length)) {
      const reader = new FileReader();
      reader.onload = () => {
        if (typeof reader.result === "string") {
          images.current = [...images.current, reader.result].slice(0, 4);
          setCount(images.current.length);
          if (!value.trim()) onChange(" ");
        }
      };
      reader.readAsDataURL(file);
    }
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
        if (command.id === "clear") { onChange(""); images.current = []; setCount(0); clearStashedImages(storageKey); }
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
    <textarea aria-label={label} value={value} disabled={disabled} maxLength={24000} onChange={event => onChange(event.target.value)} onPaste={paste} />
    {count > 0 && <small>{t("workspace.image_attached")} · {count}</small>}
  </div>;
}
