import { useEffect, useState } from "react";
import { useI18n } from "../../i18n";
import RemoteConsole from "../remote/RemoteConsole";
import type { Policy } from "./Coordination";
import { GroupStage, type FeedEntry } from "./GroupStage";
import type { RailArea } from "./layout/WorkbenchRail";
import type { SidebarChild } from "./layout/SessionSidebar";
import { MediaPanel } from "./MediaPanel";
import { ManagedPanel } from "./StagePanels";
import { KanbanView } from "./views/KanbanView";
import { ToolsDrawer } from "./views/ToolsDrawer";
import { WorkflowView } from "./views/WorkflowView";

interface Member { id: string; session: string; name: string; engine?: string }
interface Snapshot { room: string | null; members: Member[]; items: FeedEntry[]; policy?: Policy }

export function StageHost<T extends Snapshot>({ area, room, data, busy, highlight, focusSeq = 0, chat, creatingChat, onCreatingChat, childrenList, onOpenChild, hasSpecialists, run, setData, setChat, jump, openSession, inviteMedia }: {
  area: RailArea;
  room: string;
  data: T;
  busy: boolean;
  highlight: string | null;
  focusSeq?: number;
  chat: string;
  creatingChat: boolean;
  onCreatingChat: (open: boolean) => void;
  childrenList: SidebarChild[];
  onOpenChild: (child: SidebarChild) => void;
  hasSpecialists: boolean;
  run: (job: () => Promise<void>) => void;
  setData: (next: T) => void;
  setChat: (id: string) => void;
  jump: (task: string) => void;
  openSession: (room: string, bot: string) => void;
  inviteMedia: () => void;
}) {
  const { t } = useI18n();
  const [groupTab, setGroupTab] = useState<"group" | "board" | "flow">("group");
  useEffect(() => { if (focusSeq) setGroupTab("group"); }, [focusSeq]);

  if (area === "media") return <MediaPanel key={room} room={room} members={data.members} hasSpecialists={hasSpecialists} invite={inviteMedia} />;
  if (area === "tools") return <ToolsDrawer room={room} members={data.members} busy={busy} run={run} />;
  if (area === "remote") return <RemoteConsole embedded room={room} />;

  if (area === "group") {
    return <div className="wb-stage">
      <div className="wb-subtabs" role="tablist">
        {(["group", "board", "flow"] as const).map(tab => <button key={tab} type="button" role="tab"
          aria-pressed={groupTab === tab} onClick={() => setGroupTab(tab)}>{t(`workspace.${tab}`)}</button>)}
      </div>
      {groupTab === "board" && <KanbanView items={data.items} onOpen={jump} />}
      {groupTab === "flow" && <WorkflowView key={room} room={room} busy={busy} run={run} jump={jump} />}
      {groupTab === "group" && <GroupStage data={data} busy={busy} highlight={highlight} focusSeq={focusSeq} run={run} setData={setData} jump={jump} openSession={openSession} />}
    </div>;
  }

  return <ManagedPanel key={room} room={room} selected={chat} select={setChat} creating={creatingChat}
    onCreating={onCreatingChat} childrenList={childrenList} onOpenChild={onOpenChild} />;
}
