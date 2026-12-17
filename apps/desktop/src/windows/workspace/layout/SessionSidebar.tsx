import { ChevronDown, ChevronRight, FolderOpen, FolderPlus, GitBranch, Inbox, PanelLeftClose, Plus, Trash2 } from "lucide-react";
import { useState } from "react";
import { AgentIcon } from "../../../components/AgentBadge";
import { useI18n } from "../../../i18n";
import { FILTER_ENGINES, toAgentKind } from "./engineMeta";

export interface SidebarChild { id: string; name: string; status: string; engine?: string | null; chatId?: string | null; text?: string }
export interface SidebarChat { id: string; room: string; name: string; engine: string; status: string; cwd: string; handoffFrom?: string | null; pending?: boolean; children?: SidebarChild[] }
export interface SidebarProject { id: string; name: string; root: string; rooms: { id: string; name: string }[]; chats?: SidebarChat[]; pendingCount?: number }

export function SessionSidebar({ hostname, projects, currentRoom, currentChat, inbox, attentionCount, busy, onCollapse, onOpenProject, onPathOpen, pathEntry, pathValue, onPathValue, onToggleInbox, onSelectChat, onSelectRoom, onNewChat, onDeleteProject, onToggleWorktrees }: {
  hostname: string;
  projects: SidebarProject[];
  currentRoom: string | null;
  currentChat: string;
  inbox: boolean;
  attentionCount: number;
  busy: boolean;
  onCollapse: () => void;
  onOpenProject: () => void;
  onPathOpen: (path: string) => void;
  pathEntry: boolean;
  onTogglePathEntry: () => void;
  pathValue: string;
  onPathValue: (value: string) => void;
  onToggleInbox: () => void;
  onSelectChat: (room: string, chat: string) => void;
  onSelectRoom: (room: string) => void;
  onNewChat: (room: string) => void;
  onDeleteProject: (project: string) => void;
  onToggleWorktrees: () => void;
}) {
  const { t } = useI18n();
  const [filter, setFilter] = useState<string>("all");
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const matchesFilter = (engine?: string | null) => filter === "all" || (engine ?? "codex").startsWith(filter.split("-")[0]);

  return <aside className="wb-sidebar">
    <div className="wb-side-head">
      <button type="button" className="wb-icon-btn" title={t("workspace.toggle_sidebar")} aria-label={t("workspace.toggle_sidebar")} onClick={onCollapse}>
        <PanelLeftClose size={15} />
      </button>
      <span className="wb-side-host" title={hostname}>{hostname || t("workspace.title")}</span>
      <button type="button" className="wb-icon-btn" title={t("workspace.open")} aria-label={t("workspace.open")} disabled={busy} onClick={onOpenProject}>
        <FolderPlus size={15} />
      </button>
    </div>

    <div className="wb-filter-bar" role="group" aria-label={t("workspace.filter_all")}>
      <button type="button" className="wb-filter-all" aria-pressed={filter === "all"} onClick={() => setFilter("all")}>
        {t("workspace.filter_all")}
      </button>
      {FILTER_ENGINES.map(engine => <button key={engine} type="button" className="wb-filter-chip" title={engine}
        aria-label={engine} aria-pressed={filter === engine} onClick={() => setFilter(filter === engine ? "all" : engine)}>
        <AgentIcon agent={toAgentKind(engine)} size={13} />
      </button>)}
    </div>

    {pathEntry && <form className="wb-inline-form" onSubmit={event => { event.preventDefault(); onPathOpen(pathValue); }}>
      <input aria-label={t("workspace.path")} placeholder={t("workspace.path")} value={pathValue} onChange={event => onPathValue(event.target.value)} required />
      <button disabled={busy}>{t("workspace.open")}</button>
    </form>}

    <div className="wb-tree" role="tree" aria-label={t("workspace.projects")}>
      {projects.map(project => {
        const isClosed = Boolean(collapsed[project.id]);
        const primaryRoom = project.rooms[0]?.id ?? "";
        const chats = (project.chats ?? []).filter(chat => matchesFilter(chat.engine));
        return <div className="wb-tree-group" key={project.id}>
          <div className="wb-tree-head">
            <button type="button" className="wb-tree-toggle" aria-expanded={!isClosed} onClick={() => setCollapsed(cur => ({ ...cur, [project.id]: !cur[project.id] }))}>
              {isClosed ? <ChevronRight size={13} /> : <ChevronDown size={13} />}
              <FolderOpen size={13} />
              <span title={project.root}>{project.name}</span>
              {isClosed && !!project.pendingCount && <span className="wb-req-badge">{project.pendingCount}</span>}
            </button>
            {primaryRoom && <button type="button" className="wb-icon-btn" title={t("workspace.managed_new")} disabled={busy}
              onClick={() => onNewChat(primaryRoom)}><Plus size={13} /></button>}
            <button type="button" className="wb-icon-btn" title={t("workspace.delete_project")} disabled={busy}
              onClick={() => onDeleteProject(project.id)}><Trash2 size={12} /></button>
          </div>

          {!isClosed && chats.map(chat => <div key={chat.id}>
            <button type="button" className="wb-session-row" data-current={chat.id === currentChat && !inbox} title={chat.name} disabled={busy}
              onClick={() => onSelectChat(chat.room, chat.id)}>
              <span className="wb-session-icon"><AgentIcon agent={toAgentKind(chat.engine)} size={17} />
                {(chat.pending || ["running", "stopping"].includes(chat.status)) &&
                  <span className="wb-status-dot" data-pending={!!chat.pending} />}</span>
              <span className="wb-session-title">{chat.name}</span>
              {chat.pending && <span className="wb-req-badge" aria-label={t("workspace.request_count", { count: 1 })}>
                <span>{t("workspace.request_count", { count: 1 })}</span><b>1</b></span>}
            </button>
            {(chat.children ?? []).map(child => <button key={child.id} type="button" className="wb-session-child"
              title={child.text ?? child.name} onClick={() => child.chatId ? onSelectChat(chat.room, child.chatId) : onSelectRoom(chat.room)}>
              ↳ <AgentIcon agent={toAgentKind(child.engine ?? chat.engine)} size={15} /><span>{child.name}</span>
            </button>)}
          </div>)}

          {!isClosed && chats.length === 0 && project.rooms.map(room => <button key={room.id} type="button" className="wb-session-row"
            data-current={room.id === currentRoom && !currentChat && !inbox} disabled={busy} onClick={() => onSelectRoom(room.id)}>
            <FolderOpen size={14} />
            <span className="wb-session-title">{room.name}</span>
          </button>)}
        </div>;
      })}
    </div>

    <div className="wb-side-foot">
      <button type="button" className="wb-inbox-button" aria-pressed={inbox} disabled={busy} onClick={onToggleInbox}>
        <Inbox size={14} />{t("workspace.inbox")}{attentionCount > 0 && <span>{attentionCount}</span>}
      </button>
      {currentRoom && <button type="button" className="wb-inbox-button" disabled={busy} onClick={onToggleWorktrees}>
        <GitBranch size={14} />{t("workspace.worktrees")}
      </button>}
    </div>
  </aside>;
}
