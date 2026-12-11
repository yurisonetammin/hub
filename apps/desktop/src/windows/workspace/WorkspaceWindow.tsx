import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ArrowUp, FolderOpen, FolderPlus, GitBranch, ImageIcon, Inbox, MessageSquare, Plus, RefreshCw, Settings2, Trash2, Users, Video } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useI18n } from "../../i18n";
import { api } from "../../api";
import { AttentionPanel, DEFAULT_POLICY, PolicyControls, WorktreePanel, type Attention, type Child, type Policy, type Worktree } from "./Coordination";
import { engineName } from "./StagePanels";
import { StageHost, type Stage } from "./StageHost";
import { CommandPalette } from "./views/CommandPalette";
import { TerminalDock } from "./views/TerminalDock";
import { applyWorkspace, useEventCursor, type WorkspaceEvent } from "./workspaceEvents";
import { stageAction, stashDraft } from "./workspaceApi";
import "./workspace.css";
import "./panels.css";

interface Room { id: string; name: string }
interface Project { id: string; name: string; root: string; rooms: Room[] }
interface Member { id: string; session: string; name: string; engine?: string }
interface Candidate { id: string; title: string; projectName?: string; reachable?: boolean; reason?: string; surface?: string }
interface Entry { id: string; kind: "message" | "task"; text: string; at: number; bot?: string; status?: string; result?: string; detail?: string; parent?: string; notice?: string; children?: Child[]; botId?: string }
interface Snapshot { projects: Project[]; room: string | null; members: Member[]; items: Entry[]; policy?: Policy; attention?: Attention[]; quotaStatus?: string; eventSeq?: number }
type Action = {kind: string; [key: string]: unknown};

type Capture = { id?: string; text?: string; image?: string; target?: string };
const clean: Snapshot = {projects: [], room: null, members: [], items: []};
const action = <T,>(value: Action) => invoke<T>("workspace_action", {action: value});
const stages: Stage[] = ["group", "managed", "media", "board", "diff", "files", "flow", "tools", "remote"];

export default function WorkspaceWindow({appearance}: {appearance: string}) {
  const {t} = useI18n();
  const [data, setData] = useState<Snapshot>(clean);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [invite, setInvite] = useState<Candidate[] | null>(null);
  const [choice, setChoice] = useState("");
  const [name, setName] = useState("");
  const [newRoom, setNewRoom] = useState(false);
  const [roomName, setRoomName] = useState("");
  const [path, setPath] = useState("");
  const [pathEntry, setPathEntry] = useState(false);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [inbox, setInbox] = useState(false);
  const [stage, setStage] = useState<Stage>(() => new URLSearchParams(window.location.search).get("chat") ? "managed" : "group");
  const [palette, setPalette] = useState(false);
  const [chat, setChat] = useState(() => new URLSearchParams(window.location.search).get("chat") ?? "");
  const stageRef = useRef(stage);
  const chatRef = useRef(chat);
  stageRef.current = stage;
  chatRef.current = chat;
  const [worktrees, setWorktrees] = useState<Worktree[] | null>(null);
  const [status, setStatus] = useState("");
  const [highlight, setHighlight] = useState(() => new URLSearchParams(window.location.search).get("task"));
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
  const room = data.projects.flatMap(project => project.rooms).find(room => room.id === data.room);
  const project = data.projects.find(project => project.rooms.some(item => item.id === data.room));
  const selected = invite?.find(candidate => candidate.id === choice);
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
      void action<Snapshot>({kind: "snapshot"}).then(next => {
        if (!active || started !== revision.current) return;
        cursor.noteSnapshot(next.eventSeq, () => setData(next), event => {
          const patched = applyWorkspace(dataRef.current, event);
          if (patched === "refresh") { refresh(); return; }
          if (patched) { dataRef.current = patched; setData(patched); }
        });
      }).catch(reason => { if (active && started === revision.current) setError(String(reason)); });
    };
    refresh();
    const focus = listen<string>("workspace://focus-task", event => {
      if (active) { setInbox(false); setStage("group"); setHighlight(event.payload); refresh(); }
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
      const key = stageRef.current === "managed" && chatRef.current ? `agent-hud-workspace-draft:chat:${chatRef.current}` : roomId ? `agent-hud-workspace-draft:${roomId}` : "";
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
      setInbox(false);
      setStage("managed");
      setChat(nextChat);
      if (nextRoom && nextRoom !== dataRef.current.room) {
        void action<Snapshot>({ kind: "select_room", room: nextRoom }).then(next => { if (active) { adopt(next); setStage("managed"); setChat(nextChat); } });
      }
    });
    const onSlash = (event: Event) => {
      const command = (event as CustomEvent<string>).detail;
      if (command === "review") { setInbox(false); setStage("diff"); }
      if (command === "worktree" && dataRef.current.room) void action<Worktree[]>({ kind: "worktrees", room: dataRef.current.room }).then(setWorktrees);
    };
    window.addEventListener("agent-hud-slash", onSlash);
    const timer = window.setInterval(() => { if (active) refresh(); }, 30_000);
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") { event.preventDefault(); setPalette(value => !value); }
    };
    window.addEventListener("keydown", onKey);
    return () => { active = false; window.clearInterval(timer); window.removeEventListener("keydown", onKey); window.removeEventListener("agent-hud-slash", onSlash); void focus.then(off => off()); void events.then(off => off()); void drafts.then(off => off()); void focusChat.then(off => off()); };
  }, []);

  async function run(job: () => Promise<void>) {
    revision.current += 1;
    setBusy(true);
    setError("");
    setStatus("");
    try { await job(); } catch (reason) { setError(String(reason)); }
    finally { revision.current += 1; setBusy(false); }
  }

  function changeRoom(next: Snapshot) {
    adopt(next);
    setInvite(null);
    setNewRoom(false);
    setInbox(false);
    setStage("group");
    setChat("");
    setWorktrees(null);
    setDeleting(null);
    setHighlight(null);
  }

  const open = (chosen: string) => action<Snapshot>({kind: "open_project", path: chosen}).then(next => {
    changeRoom(next);
    setPathEntry(false);
  });
  const chooseFolder = () => void run(async () => {
    const picked = await invoke<string | null>("workspace_pick_folder");
    if (picked) await open(picked);
  });
  const loadCandidates = () => void run(async () => {
    if (!room) return;
    setInvite(await action<Candidate[]>({kind: "candidates", room: room.id}));
    setChoice("");
    setName("");
  });
  const jump = (task: string) => void run(async () => {
    const next = await action<Snapshot>({kind: "focus_task", task});
    if (next.room !== data.room) changeRoom(next);
    else { adopt(next); setInbox(false); }
    setStage("group");
    setHighlight(task);
  });
  const openSession = (room: string, bot: string) => void run(async () => {
    const context = room === data.room ? data : await action<Snapshot>({kind: "snapshot", room});
    const member = context.members.find(item => item.id === bot);
    if (member?.session.startsWith("media:")) {
      if (room !== data.room) changeRoom(await action({kind: "select_room", room}));
      setStage("media"); setInbox(false);
      return;
    }
    if (member?.session.startsWith("managed:")) {
      if (room !== data.room) changeRoom(await action({kind: "select_room", room}));
      setChat(member.session.slice("managed:".length)); setStage("managed"); setInbox(false);
      return;
    }
    await action({kind: "open_session", room, bot});
  });
  const loadWorktrees = (room: string) => void run(async () => {
    setWorktrees(await action<Worktree[]>({kind: "worktrees", room}));
  });

  return <main className="workbench" data-theme={appearance}>
    <aside className="wb-navigation">
      <div className="wb-brand"><span className="wb-dot" />Agent HUD</div>
      <button className="wb-open" onClick={chooseFolder} disabled={busy}><FolderPlus size={17} />{t("workspace.open")}</button>
      <button className="wb-subtle" onClick={() => setPathEntry(!pathEntry)}>{t("workspace.path")}</button>
      {pathEntry && <form className="wb-inline-form" onSubmit={e => {e.preventDefault(); void run(() => open(path));}}>
        <input aria-label={t("workspace.path")} value={path} onChange={e => setPath(e.target.value)} required />
        <button disabled={busy}>{t("workspace.open")}</button>
      </form>}
      <nav aria-label={t("workspace.projects")}>
        <button className="wb-inbox-button" onClick={() => setInbox(!inbox)} aria-pressed={inbox} disabled={busy}>
          <Inbox size={16} />{t("workspace.inbox")}{attention.length > 0 && <span>{attention.length}</span>}
        </button>
        {data.projects.map(item => <div className="wb-project" key={item.id}>
          <div className="wb-project-label" title={item.root}><FolderOpen size={15} /><span>{item.name}</span></div>
          {item.rooms.map(group => <button key={group.id} data-current={group.id === data.room} disabled={busy}
            onClick={() => void run(async () => changeRoom(await action({kind: "select_room", room: group.id})))}>
            <MessageSquare size={14} /><span>{group.name}</span>
          </button>)}
        </div>)}
      </nav>
      <button className="wb-settings" onClick={() => void run(async () => {await api.openSettingsWindow("agents");})}>
        <Settings2 size={16} />{t("workspace.harness")}
      </button>
    </aside>
    <section className="wb-conversation">
      <header className="wb-header">
        <div><h1>{inbox ? t("workspace.inbox") : room?.name ?? t("workspace.title")}</h1>{project && !inbox && <p title={project.root}>{project.root}</p>}{data.quotaStatus && <small>{t(`workspace.quota_${data.quotaStatus}`)}</small>}</div>
        {project && room && !inbox && <div className="wb-actions">
          <button aria-label={t("workspace.worktrees")} title={t("workspace.worktrees")} disabled={busy}
            onClick={() => worktrees ? setWorktrees(null) : loadWorktrees(room.id)}><GitBranch size={17} /></button>
          <button aria-label={t("workspace.new_room")} title={t("workspace.new_room")} onClick={() => setNewRoom(!newRoom)}><Plus size={17} /></button>
          <button aria-label={t("workspace.delete_project")} title={t("workspace.delete_project")} disabled={busy} onClick={() => setDeleting(project.id)}><Trash2 size={17} /></button>
        </div>}
      </header>
      {room && !inbox && <nav className="wb-stage-tabs" aria-label={t("workspace.title")}>
        {stages.map(item => <button type="button" key={item} aria-pressed={stage === item}
          onClick={() => setStage(item)}>{t(`workspace.${item}`)}</button>)}
      </nav>}
      {project && deleting === project.id && !inbox && <div className="wb-project-delete" role="group" aria-label={t("workspace.delete_project")}>
        <strong>{t("workspace.delete_project")} · {project.name}</strong>
        <p>{t("workspace.delete_project_notice")}</p>
        <div className="wb-actions">
          <button type="button" disabled={busy} onClick={() => setDeleting(null)}>{t("workspace.done")}</button>
          <button type="button" className="wb-danger" disabled={busy} onClick={() => void run(async () => {
            changeRoom(await action({kind: "delete_project", project: project.id}));
          })}>{t("workspace.delete_project")}</button>
        </div>
      </div>}
      {newRoom && project && !inbox && <form className="wb-inline-form wb-new" onSubmit={e => {
        e.preventDefault(); void run(async () => { changeRoom(await action({kind: "new_room", project: project.id, name: roomName})); setRoomName(""); });
      }}><input aria-label={t("workspace.room_name")} placeholder={t("workspace.room_name")} value={roomName} maxLength={80} required onChange={e => setRoomName(e.target.value)} /><button disabled={busy}>{t("workspace.create")}</button></form>}
      {error && <div className="wb-error" role="alert">{error}</div>}
      {status && <div className="wb-info" role="status">{status}</div>}
      {inbox ? <AttentionPanel items={attention} disabled={busy} jump={jump} open={openSession} acknowledge={task => void run(async () => {
        adopt(await action({kind: "acknowledge_failure", task}));
      })} resolve={(item, command, fields) => void run(async () => {
        if (item.kind === "media_draft") await stageAction("media", "approve", {job: item.id});
        else if (item.kind === "workflow_gate") await action({ kind: "workflow", action: { kind: command, room: item.room, run: item.id, gate: item.gate, ...fields } });
        else await stageAction("managed", command, {chat: item.id, ...fields});
        adopt(await action({kind: "snapshot"}));
      })} /> : room ? <StageHost stage={stage} room={room.id} data={data} busy={busy} highlight={highlight} chat={chat}
        hasSpecialists={data.members.some(member => member.session.startsWith("media:"))} run={run} setData={adopt} setChat={setChat}
        jump={jump} openSession={openSession} inviteMedia={() => void run(async () => adopt(await action({kind: "media_specialists", room: room.id})))} />
        : <div className="wb-empty"><MessageSquare size={27} /><h2>{t("workspace.open")}</h2><p>{t("workspace.empty_project_hint")}</p></div>}
      {room && !inbox && <TerminalDock room={room.id} />}
      <CommandPalette open={palette} projects={data.projects} room={data.room} onClose={() => setPalette(false)}
        onRoom={id => void run(async () => { changeRoom(await action({kind: "select_room", room: id})); setStage("group"); })}
        onChat={id => { setChat(id); setStage("managed"); setInbox(false); }} />
    </section>
    <aside className="wb-members">
      {room && <PolicyControls key={room.id} policy={policy} members={data.members} disabled={busy} update={next => void run(async () => {
        adopt(await action({kind: "update_policy", room: room.id, commander: next.commander, paused: next.paused, parallel: next.parallel}));
      })} savePrompt={prompt => void run(async () => {
        await action({ kind: "board", action: { kind: "commander_prompt", room: room.id, prompt } });
        adopt(await action({kind: "snapshot"}));
      })} saveBudget={(daily, task) => void run(async () => {
        adopt(await action({kind: "set_budget", room: room.id, daily, task}));
      })} />}
      {room && worktrees && <WorktreePanel key={room.id} items={worktrees} disabled={busy} create={async (branch, base) => {
        const created = await action<{needsTrust?: boolean}>({kind: "git", action: {kind: "create", room: room.id, branch: branch || null, base: base || "HEAD"}});
        setWorktrees(await action({kind: "worktrees", room: room.id}));
        setStatus(t("workspace.worktree_created"));
        return created.needsTrust === true;
      }} trust={async () => { await action({kind: "git", action: {kind: "trust_setup", room: room.id, accept: true}}); }}
        copy={root => void run(async () => { await navigator.clipboard.writeText(root); setStatus(t("workspace.path_copied")); })} />}
      <header><h2><Users size={16} />{t("workspace.members")}</h2>{room && <button aria-label={t("workspace.invite")} onClick={loadCandidates} disabled={busy}><Plus size={17} /></button>}</header>
      {invite && room && <form className="wb-invite" onSubmit={e => {
        e.preventDefault(); void run(async () => {
          adopt(await action({kind: "invite", room: room.id, session: choice, name})); setInvite(null);
        });
      }}>
        {invite.length === 0 && <p>{t("workspace.no_candidates")}</p>}
        <select aria-label={t("workspace.conversation")} value={choice} required onChange={e => {
          const candidate = invite.find(item => item.id === e.target.value);
          setChoice(e.target.value); setName(candidate?.title.slice(0, 64) ?? "");
        }}><option value="">{t("workspace.conversation")}</option>{invite.map(item =>
          <option key={item.id} value={item.id}>{[item.title, item.projectName, item.surface || "Codex"].filter(Boolean).join(" · ")}</option>)}
        </select>
        {selected && <input aria-label={t("workspace.bot_name")} placeholder={t("workspace.bot_name")} value={name} maxLength={64} required onChange={e => setName(e.target.value)} />}
        {selected && selected.reachable !== true && <small>{selected.reason || t("workspace.delivery_unverified")}</small>}
        <div><button disabled={busy || !choice || !name.trim()}>{t("workspace.invite")}</button>
          <button type="button" title={t("workspace.refresh")} aria-label={t("workspace.refresh")} onClick={loadCandidates} disabled={busy}><RefreshCw size={14} /></button>
          <button type="button" onClick={() => setInvite(null)}>{t("workspace.done")}</button></div>
      </form>}
      {data.members.map(member => <div className="wb-member" key={member.id}>
        <span className="wb-avatar">{member.session.startsWith("media:")
          ? member.session.endsWith(":image") ? <ImageIcon size={15} /> : <Video size={15} />
          : Array.from(member.name)[0]}</span>
        <div><strong>{member.name}</strong><small>{member.id === policy.commander ? t("workspace.commander") : member.session.startsWith("media:") ? "Gemini" : engineName(member.engine)}</small></div>
        {room && <button type="button" className="wb-subtle" title={t("workspace.conversation")} aria-label={`${member.name} · ${t("workspace.open_original")}`}
          onClick={() => openSession(room.id,member.id)} disabled={busy}><ArrowUp size={13} /></button>}
      </div>)}
    </aside>
  </main>;
}
