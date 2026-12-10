import { useEffect, useMemo, useState } from "react";
import { useI18n } from "../../../i18n";
import { stageAction } from "../workspaceApi";

interface Room { id: string; name: string }
interface Project { id: string; name: string; rooms: Room[] }
interface Chat { id: string; name: string }

export function CommandPalette({ open, projects, room, onClose, onRoom, onChat }: {
  open: boolean;
  projects: Project[];
  room: string | null;
  onClose: () => void;
  onRoom: (id: string) => void;
  onChat: (id: string) => void;
}) {
  const { t } = useI18n();
  const [query, setQuery] = useState("");
  const [chats, setChats] = useState<Chat[]>([]);
  useEffect(() => {
    if (!open) return;
    setQuery("");
    if (!room) return;
    void stageAction<Chat[]>("managed", "list", { room }).then(setChats).catch(() => setChats([]));
  }, [open, room]);
  const rooms = useMemo(() => projects.flatMap(project => project.rooms.map(item => ({ ...item, project: project.name })))
    .filter(item => `${item.project} ${item.name}`.toLowerCase().includes(query.trim().toLowerCase())), [projects, query]);
  const shownChats = chats.filter(item => item.name.toLowerCase().includes(query.trim().toLowerCase()));
  if (!open) return null;
  return <div className="wb-palette" role="dialog" aria-label={t("workspace.palette")}>
    <input autoFocus aria-label={t("workspace.palette")} value={query} onChange={event => setQuery(event.target.value)} onKeyDown={event => { if (event.key === "Escape") onClose(); }} />
    <div>
      {rooms.map(item => <button type="button" key={item.id} onClick={() => { onRoom(item.id); onClose(); }}>{item.project} · {item.name}</button>)}
      {shownChats.map(item => <button type="button" key={item.id} onClick={() => { onChat(item.id); onClose(); }}>{t("workspace.managed")} · {item.name}</button>)}
      {rooms.length === 0 && shownChats.length === 0 && <p>{t("workspace.palette_empty")}</p>}
    </div>
    <button type="button" onClick={onClose}>{t("workspace.done")}</button>
  </div>;
}
