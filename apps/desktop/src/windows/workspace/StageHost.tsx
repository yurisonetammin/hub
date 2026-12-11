import { MediaPanel } from "./MediaPanel";
import { ManagedPanel } from "./StagePanels";
import { GroupStage, type FeedEntry } from "./GroupStage";
import { DiffPanel } from "./views/DiffPanel";
import { FilesDrawer } from "./views/FilesDrawer";
import { insertDraft } from "./workspaceApi";
import { KanbanView } from "./views/KanbanView";
import { ToolsDrawer } from "./views/ToolsDrawer";
import { WorkflowView } from "./views/WorkflowView";
import RemoteConsole from "../remote/RemoteConsole";
import type { Policy } from "./Coordination";

export type Stage = "group" | "managed" | "media" | "board" | "diff" | "files" | "flow" | "tools" | "remote";

interface Member { id: string; session: string; name: string; engine?: string }
interface Snapshot { room: string | null; members: Member[]; items: FeedEntry[]; policy?: Policy }

export function StageHost<T extends Snapshot>({ stage, room, data, busy, highlight, chat, hasSpecialists, run, setData, setChat, jump, openSession, inviteMedia }: {
  stage: Stage;
  room: string;
  data: T;
  busy: boolean;
  highlight: string | null;
  chat: string;
  hasSpecialists: boolean;
  run: (job: () => Promise<void>) => void;
  setData: (next: T) => void;
  setChat: (id: string) => void;
  jump: (task: string) => void;
  openSession: (room: string, bot: string) => void;
  inviteMedia: () => void;
}) {
  if (stage === "managed") return <ManagedPanel key={room} room={room} selected={chat} select={setChat} />;
  if (stage === "media") return <MediaPanel key={room} room={room} members={data.members} hasSpecialists={hasSpecialists} invite={inviteMedia} />;
  if (stage === "board") return <KanbanView items={data.items} onOpen={jump} />;
  if (stage === "diff") return <DiffPanel room={room} busy={busy} run={run} />;
  if (stage === "files") return <FilesDrawer room={room} busy={busy} run={run} onInsert={path => insertDraft(room, chat, path)} />;
  if (stage === "flow") return <WorkflowView key={room} room={room} busy={busy} run={run} jump={jump} />;
  if (stage === "tools") return <ToolsDrawer room={room} members={data.members} busy={busy} run={run} />;
  if (stage === "remote") return <RemoteConsole embedded room={room} />;
  return <GroupStage data={data} busy={busy} highlight={highlight} run={run} setData={setData} jump={jump} openSession={openSession} />;
}
