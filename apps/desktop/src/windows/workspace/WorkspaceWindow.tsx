import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { FolderOpen, FolderPlus, PanelLeftOpen, PanelRight, Plus, Terminal } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { AgentIcon } from "../../components/AgentBadge";
import { useI18n } from "../../i18n";
import { AttentionPanel, DEFAULT_POLICY, type Attention, type Child, type Policy, type Worktree } from "./Coordination";
import { toAgentKind } from "./layout/engineMeta";
import { RightInspector, type InspectorTab } from "./layout/RightInspector";
import { SessionSidebar, type SidebarChat, type SidebarProject } from "./layout/SessionSidebar";
import { WorkbenchRail, type QuotaRing, type RailArea } from "./layout/WorkbenchRail";
import { StageHost } from "./StageHost";
import { engineName } from "./StagePanels";
import { CommandPalette } from "./views/CommandPalette";
import { TerminalDock } from "./views/TerminalDock";
import { stageAction, stashDraft } from "./workspaceApi";
import { applyWorkspace, useEventCursor, type WorkspaceEvent } from "./workspaceEvents";
import "./workspace.css";
import "./panels.css";
import { useWorkbenchTheme } from "./themes/WorkbenchTheme";
import { defaultPanes } from "./layoutMode";
import "./themes/palettes.css";
import "./themes/shell.css";
import "./themes/conversation.css";

interface Room { id: string; name: string }
interface Project { id: string; name: string; root: string; rooms: Room[] }
interface Member { id: string; session: string; name: string; engine?: string }
interface Entry { id: string; kind: "message" | "task"; text: string; at: number; bot?: string; status?: string; result?: string; detail?: string; parent?: string; notice?: string; children?: Child[]; botId?: string }
interface SidebarState { hostname?: string; projects?: SidebarProject[] }
interface Snapshot {
  projects: Project[]; room: string | null; members: Member[]; items: Entry[]; policy?: Policy;
  attention?: Attention[]; quotaStatus?: string; eventSeq?: number; quotaRings?: QuotaRing[]; sidebar?: SidebarState;
}
type Action = { kind: string; [key: string]: unknown };
type Capture = { id?: string; text?: string; image?: string; target?: string };
const clean: Snapshot = { projects: [], room: null, members: [], items: [] };
const action = <T,>(value: Action) => invoke<T>("workspace_action", { action: value });

export default function WorkspaceWindow() {
  const { t } = useI18n();
  const theme = useWorkbenchTheme();
  const [data, setData] = useState<Snapshot>(clean);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");
  const [area, setArea] = useState<RailArea>(() => new URLSearchParams(window.location.search).has("task") ? "group" : "sessions");
  const [sidebarOpen, setSidebarOpen] = useState(() => defaultPanes(window.innerWidth).sidebar);
  const [inspectorOpen, setInspectorOpen] = useState(() => defaultPanes(window.innerWidth).inspector);
  const layoutBucket = useRef(defaultPanes(window.innerWidth).bucket);
  useEffect(() => {
    const resize = () => {
      const next = defaultPanes(window.innerWidth);
      if (next.bucket === layoutBucket.current) return;
      layoutBucket.current = next.bucket;
      setSidebarOpen(next.sidebar);
      setInspectorOpen(next.inspector);
    };
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);
  useEffect(() => {
    if (!sidebarOpen || window.innerWidth >= 960) return;
    const close = (e: KeyboardEvent) => { if (e.key === "Escape") setSidebarOpen(false); };
    window.addEventListener("keydown", close);
    return () => window.removeEventListener("keydown", close);
  }, [sidebarOpen]);
  const [inspTab, setInspTab] = useState<InspectorTab>("timeline");
  const [creatingChat, setCreatingChat] = useState(false);
  const [terminalOpen, setTerminalOpen] = useState(false);
  const [newRoom, setNewRoom] = useState(false);
  const [roomName, setRoomName] = useState("");
  const [path, setPath] = useState("");
  const [pathEntry, setPathEntry] = useState(false);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [inbox, setInbox] = useState(false);
  const [palette, setPalette] = useState(false);
  const [chat, setChat] = useState(() => new URLSearchParams(window.location.search).get("chat") ?? "");
  const [worktrees, setWorktrees] = useState<Worktree[] | null>(null);
  const [highlight, setHighlight] = useState(() => new URLSearchParams(window.location.search).get("task"));
  const [focusSeq, setFocusSeq] = useState(() => Number(new URLSearchParams(window.location.search).get("seq") || "0"));
  const focusFloor = useRef(focusSeq);
  const areaRef = useRef(area);
  const chatRef = useRef(chat);
  areaRef.current = area;
  chatRef.current = chat;
  const revision = useRef(0);
  const cursor = useEventCursor();
  const pendingCapture = useRef<Capture[]>([]);
  const dataRef = useRef(data);
  dataRef.current = data;

  const adopt = (next: Snapshot) => {
    cursor.noteSnapshot(next.eventSeq, () => { dataRef.current = next; setData(next); }, event => {
      const patched = applyWorkspace(dataRef.current, event);
      if (patched && patched !== "refresh") { dataRef.current = patched; setData(patched); }
    });
  };
  const room = data.projects.flatMap(project => project.rooms).find(item => item.id === data.room);
  const project = data.projects.find(item => item.rooms.some(r => r.id === data.room));
  const sidebarProjects: SidebarProject[] = data.sidebar?.projects ?? data.projects;
  const activeChat: SidebarChat | undefined = !inbox && area === "sessions" ? sidebarProjects.flatMap(p => p.chats ?? []).find(c => c.id === chat) : undefined;
  const policy = data.policy ?? DEFAULT_POLICY;
  const attention = data.attention ?? [];

  useEffect(() => {
    if (!data.room) return;
    for (const capture of pendingCapture.current.splice(0)) {
      stashDraft(`agent-hud-workspace-draft:${data.room}`, capture.text, capture.image);
    }
  }, [data.room]);

  useEffect(() => {
    let active = true;
    const refresh = () => {
      const started = revision.current;
      void action<Snapshot>({ kind: "snapshot" }).then(next => {
        if (!active || started !== revision.current) return;
        cursor.noteSnapshot(next.eventSeq, () => setData(next), event => {
          const patched = applyWorkspace(dataRef.current, event);
          if (patched === "refresh") { refresh(); return; }
          if (patched) { dataRef.current = patched; setData(patched); }
        });
      }).catch(reason => { if (active && started === revision.current) setError(String(reason)); });
    };
    const openTask = (task: string, seq: number) => {
      if (!task || seq < focusFloor.current) return;
      focusFloor.current = seq;
      setInbox(false); setArea("group"); setHighlight(task); setFocusSeq(seq);
      void action<Snapshot>({ kind: "focus_task", task }).then(next => {
        if (!active || focusFloor.current !== seq) return;
        adopt(next);
      }).catch(reason => { if (active && focusFloor.current === seq) setError(String(reason)); });
    };
    const bootTask = new URLSearchParams(window.location.search).get("task");
    if (bootTask) openTask(bootTask, Number(new URLSearchParams(window.location.search).get("seq") || "1"));
    else refresh();
    const focus = listen<string | { task?: string; seq?: number }>("workspace://focus-task", event => {
      if (!active) return;
      const payload = event.payload;
      const task = typeof payload === "string" ? payload : payload?.task ?? "";
      const seq = typeof payload === "string" ? focusFloor.current + 1 : payload?.seq ?? focusFloor.current + 1;
      openTask(task, seq);
    });
    const events = listen<WorkspaceEvent>("workspace://event", event => {
      if (!active) return;
      cursor.deliver(event.payload, payload => {
        const patched = applyWorkspace(dataRef.current, payload);
        if (patched === "refresh") { refresh(); return; }
        if (patched) { dataRef.current = patched; setData(patched); }
      });
    });
    const seen = new Set<string>();
    const applyCapture = (payload: Capture | null) => {
      if (!active || !payload || (payload.target && payload.target !== "workspace")) return;
      if (payload.id && seen.has(payload.id)) return;
      if (payload.id) seen.add(payload.id);
      const roomId = dataRef.current.room;
      const key = areaRef.current === "sessions" && chatRef.current ? `agent-hud-workspace-draft:chat:${chatRef.current}` : roomId ? `agent-hud-workspace-draft:${roomId}` : "";
      if (key) stashDraft(key, payload.text, payload.image);
      else pendingCapture.current.push(payload);
      void invoke("take_workspace_inspector_draft").catch(() => {});
    };
    void invoke<Capture | null>("take_workspace_inspector_draft").then(applyCapture).catch(() => {});
    const drafts = listen<Capture>("workspace://inspector-draft", event => applyCapture(event.payload));
    const focusChat = listen<{ chat?: string; room?: string }>("workspace://focus-chat", event => {
      if (!active) return;
      const nextChat = event.payload.chat ?? "";
      const nextRoom = event.payload.room;
      setInbox(false); setArea("sessions"); setChat(nextChat);
      if (nextRoom && nextRoom !== dataRef.current.room) {
        void action<Snapshot>({ kind: "select_room", room: nextRoom }).then(next => { if (active) { adopt(next); setArea("sessions"); setChat(nextChat); } });
      }
    });
    const onSlash = (event: Event) => {
      const command = (event as CustomEvent<string>).detail;
      if (command === "review") { setInbox(false); setInspectorOpen(true); setInspTab("diff"); }
      if (command === "worktree" && dataRef.current.room) {
        void action<Worktree[]>({ kind: "worktrees", room: dataRef.current.room }).then(items => { setWorktrees(items); setInspectorOpen(true); setInspTab("tasks"); });
      }
    };
    window.addEventListener("agent-hud-slash", onSlash);
    const timer = window.setInterval(() => { if (active) refresh(); }, 30_000);
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") { event.preventDefault(); setPalette(v => !v); }
    };
    window.addEventListener("keydown", onKey);
    return () => { active = false; window.clearInterval(timer); window.removeEventListener("keydown", onKey); window.removeEventListener("agent-hud-slash", onSlash); void focus.then(off => off()); void events.then(off => off()); void drafts.then(off => off()); void focusChat.then(off => off()); };
  }, []);

  async function run(job: () => Promise<void>) {
    revision.current += 1; setBusy(true); setError(""); setStatus("");
    try { await job(); } catch (reason) { setError(String(reason)); } finally { revision.current += 1; setBusy(false); }
  }
  function changeRoom(next: Snapshot, nextChat = "") {
    if (window.innerWidth < 960) setSidebarOpen(false);
    adopt(next); setNewRoom(false); setInbox(false); setChat(nextChat); setWorktrees(null); setDeleting(null); setHighlight(null);
  }
  const open = (chosen: string) => action<Snapshot>({ kind: "open_project", path: chosen }).then(next => { changeRoom(next); setPathEntry(false); });
  const chooseFolder = () => void run(async () => { const picked = await invoke<string | null>("workspace_pick_folder"); if (picked) await open(picked); });
  const jump = (task: string) => void run(async () => {
    const next = await action<Snapshot>({ kind: "focus_task", task });
    if (next.room !== data.room) changeRoom(next); else { adopt(next); setInbox(false); }
    setArea("group"); setHighlight(task); setFocusSeq(seq => { focusFloor.current = seq + 1; return seq + 1; });
  });
  const selectChat = (targetRoom: string, targetChat: string) => void run(async () => {
    if (window.innerWidth < 960) setSidebarOpen(false);
    setInbox(false); setArea("sessions");
    if (targetRoom !== data.room) changeRoom(await action({ kind: "select_room", room: targetRoom }), targetChat);
    else setChat(targetChat);
  });
  const openSession = (targetRoom: string, bot: string) => void run(async () => {
    const context = targetRoom === data.room ? data : await action<Snapshot>({ kind: "snapshot", room: targetRoom });
    const member = context.members.find(item => item.id === bot);
    if (member?.session.startsWith("media:")) { if (targetRoom !== data.room) changeRoom(await action({ kind: "select_room", room: targetRoom })); setArea("media"); setInbox(false); return; }
    if (member?.session.startsWith("managed:")) { await selectChat(targetRoom, member.session.slice("managed:".length)); return; }
    await action({ kind: "open_session", room: targetRoom, bot });
  });

  const headerTitle = inbox ? t("workspace.inbox") : area === "sessions" && activeChat ? activeChat.name : room?.name ?? t("workspace.title");
  const headerSub = inbox ? "" : area === "sessions" && activeChat && project ? `${engineName(activeChat.engine)} · ${project.name}` : project?.root ?? "";
  const badgeState = activeChat?.pending ? "approval" : activeChat?.status === "running" ? "running" : data.quotaStatus ?? "idle";
  const badgeLabel = activeChat?.pending ? t("workspace.managed_approval") : activeChat?.status ? t(`workspace.managed_${activeChat.status}`) : data.quotaStatus ? t(`workspace.quota_${data.quotaStatus}`) : "";

  return <main className="workbench" data-skin={theme.style} data-art={theme.artwork}
    data-theme={theme.style === "song" ? "light" : "dark"} data-sidebar={sidebarOpen ? "open" : "closed"} data-inspector={inspectorOpen && room ? "open" : "closed"}>
    <WorkbenchRail area={area} theme={theme} rings={data.quotaRings ?? []} busy={busy}
      onArea={next => { setInbox(false); setArea(next); }}
      onCreate={() => { if (room) { setInbox(false); setArea("sessions"); setCreatingChat(true); } else chooseFolder(); }} />

    {sidebarOpen && <button className="wb-drawer-dismiss" type="button" aria-label={t("workspace.toggle_sidebar")} onClick={() => setSidebarOpen(false)} />}
    <SessionSidebar hostname={data.sidebar?.hostname ?? ""} projects={sidebarProjects} currentRoom={data.room} currentChat={chat}
      inbox={inbox} attentionCount={attention.length} busy={busy} onCollapse={() => setSidebarOpen(false)} onOpenProject={chooseFolder}
      pathEntry={pathEntry} onTogglePathEntry={() => setPathEntry(v => !v)} pathValue={path} onPathValue={setPath}
      onPathOpen={value => void run(() => open(value))}
      onToggleInbox={() => { if (window.innerWidth < 960) setSidebarOpen(false); setInbox(v => !v); }} onSelectChat={selectChat}
      onSelectRoom={id => void run(async () => { changeRoom(await action({ kind: "select_room", room: id })); setArea("group"); })}
      onNewChat={id => void run(async () => { if (window.innerWidth < 960) setSidebarOpen(false); if (id !== data.room) changeRoom(await action({ kind: "select_room", room: id })); setInbox(false); setArea("sessions"); setCreatingChat(true); })}
      onDeleteProject={id => setDeleting(id)}
      onToggleWorktrees={() => { if (!room) return; if (worktrees) setWorktrees(null); else void run(async () => { setWorktrees(await action({ kind: "worktrees", room: room.id })); setInspectorOpen(true); setInspTab("tasks"); }); }} />

    <section className="wb-conversation">
      <header className="wb-header">
        <div className="wb-head-main">
          {!sidebarOpen && <button type="button" className="wb-icon-btn" title={t("workspace.toggle_sidebar")} onClick={() => setSidebarOpen(true)}><PanelLeftOpen size={15} /></button>}
          {activeChat && area === "sessions" && !inbox && <AgentIcon agent={toAgentKind(activeChat.engine)} size={22} />}
          <div><h1>{headerTitle}</h1>{headerSub && <p title={project?.root}>{headerSub}</p>}</div>
        </div>
        <div className="wb-head-right">
          {badgeLabel && <span className="wb-pill-status" data-state={badgeState}>{badgeLabel}</span>}
          {room && !inbox && <button type="button" className="wb-icon-btn" title={t("workspace.new_room")} onClick={() => setNewRoom(v => !v)}><Plus size={15} /></button>}
          {room && !inbox && <button type="button" className="wb-icon-btn" title={t("workspace.terminal")} aria-pressed={terminalOpen} onClick={() => setTerminalOpen(v => !v)}><Terminal size={15} /></button>}
          {room && <button type="button" className="wb-icon-btn" title={t("workspace.inspector_title")} aria-pressed={inspectorOpen} onClick={() => setInspectorOpen(v => !v)}><PanelRight size={15} /></button>}
        </div>
      </header>

      {project && deleting === project.id && !inbox && <div className="wb-project-delete" role="group">
        <strong>{t("workspace.delete_project")} · {project.name}</strong><p>{t("workspace.delete_project_notice")}</p>
        <div className="wb-actions"><button type="button" disabled={busy} onClick={() => setDeleting(null)}>{t("workspace.done")}</button>
          <button type="button" className="wb-danger" disabled={busy} onClick={() => void run(async () => changeRoom(await action({ kind: "delete_project", project: project.id })))}>{t("workspace.delete_project")}</button></div>
      </div>}
      {newRoom && project && !inbox && <form className="wb-inline-form wb-new" onSubmit={e => { e.preventDefault(); void run(async () => { changeRoom(await action({ kind: "new_room", project: project.id, name: roomName })); setRoomName(""); }); }}>
        <input aria-label={t("workspace.room_name")} placeholder={t("workspace.room_name")} value={roomName} maxLength={80} required onChange={e => setRoomName(e.target.value)} /><button disabled={busy}>{t("workspace.create")}</button>
      </form>}
      {error && <div className="wb-error" role="alert">{error}</div>}
      {status && <div className="wb-info" role="status">{status}</div>}

      {inbox ? <AttentionPanel items={attention} disabled={busy} jump={jump} open={openSession}
        acknowledge={task => void run(async () => adopt(await action({ kind: "acknowledge_failure", task })))}
        resolve={(item, command, fields) => void run(async () => {
          if (item.kind === "media_draft") await stageAction("media", "approve", { job: item.id });
          else if (item.kind === "workflow_gate") await action({ kind: "workflow", action: { kind: command, room: item.room, run: item.id, gate: item.gate, ...fields } });
          else await stageAction("managed", command, { chat: item.id, ...fields });
          adopt(await action({ kind: "snapshot" }));
        })} />
        : room ? <StageHost area={area} room={room.id} data={data} busy={busy} highlight={highlight} focusSeq={focusSeq} chat={chat} creatingChat={creatingChat}
          onCreatingChat={setCreatingChat} childrenList={activeChat?.children ?? []}
          onOpenChild={child => child.chatId ? selectChat(room.id, child.chatId) : setArea("group")}
          hasSpecialists={data.members.some(member => member.session.startsWith("media:"))} run={run} setData={adopt} setChat={setChat}
          jump={jump} openSession={openSession} inviteMedia={() => void run(async () => adopt(await action({ kind: "media_specialists", room: room.id })))} />
        : <div className="wb-empty wb-welcome"><FolderOpen size={27} /><h2>{t("workspace.title")}</h2><p>{t("workspace.empty_project_hint")}</p>
            <button type="button" className="wb-primary" onClick={chooseFolder}><FolderPlus size={15} />{t("workspace.open")}</button></div>}

      {room && !inbox && terminalOpen && <TerminalDock room={room.id} />}
      <CommandPalette open={palette} projects={data.projects} room={data.room} onClose={() => setPalette(false)}
        onRoom={id => void run(async () => { changeRoom(await action({ kind: "select_room", room: id })); setArea("group"); })}
        onChat={id => { setChat(id); setArea("sessions"); setInbox(false); }} />
    </section>

    <RightInspector visible={inspectorOpen && !!room} tab={inspTab} room={room?.id ?? ""} chat={area === "sessions" && !inbox ? chat : ""} tasks={data.items} members={data.members} policy={policy}
      worktrees={worktrees} busy={busy} onTab={setInspTab} onClose={() => setInspectorOpen(false)} onJumpTask={jump} onJumpChat={selectChat} run={run}
      onUpdatePolicy={next => void run(async () => adopt(await action({ kind: "update_policy", room: room?.id, commander: next.commander, paused: next.paused, parallel: next.parallel })))}
      onSavePrompt={prompt => void run(async () => { await action({ kind: "board", action: { kind: "commander_prompt", room: room?.id, prompt } }); adopt(await action({ kind: "snapshot" })); })}
      onSaveBudget={(daily, task) => void run(async () => adopt(await action({ kind: "set_budget", room: room?.id, daily, task })))}
      onCreateWorktree={async (branch, base) => { const created = await action<{ needsTrust?: boolean }>({ kind: "git", action: { kind: "create", room: room?.id, branch: branch || null, base: base || "HEAD" } }); setWorktrees(await action({ kind: "worktrees", room: room?.id })); setStatus(t("workspace.worktree_created")); return created.needsTrust === true; }}
      onTrustWorktree={async () => { await action({ kind: "git", action: { kind: "trust_setup", room: room?.id, accept: true } }); }}
      onCopyPath={root => void run(async () => { await navigator.clipboard.writeText(root); setStatus(t("workspace.path_copied")); })} />
  </main>;
}
