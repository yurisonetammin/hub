import { useState } from "react";
import { useI18n } from "../../../i18n";
import { FanoutForm } from "./FanoutForm";
import { MemoryPanel } from "./MemoryPanel";
import { NotesDrawer } from "./NotesDrawer";
import { RoleList } from "./RoleList";
import { SkillsPanel } from "./SkillsPanel";
import { TriggersPanel } from "./TriggersPanel";

const tabs = ["notes", "memory", "skills", "roles", "triggers", "fanout"] as const;

export function ToolsDrawer({ room, members, busy, run }: {
  room: string;
  members: { id: string; name: string }[];
  busy: boolean;
  run: (job: () => Promise<void>) => void;
}) {
  const { t } = useI18n();
  const [tab, setTab] = useState<(typeof tabs)[number]>("notes");
  return <div className="wb-stage">
    <div className="wb-stage-tabs">{tabs.map(item => <button type="button" key={item} aria-pressed={tab === item} onClick={() => setTab(item)}>{t(`workspace.${item}`)}</button>)}</div>
    {tab === "notes" && <NotesDrawer room={room} busy={busy} run={run} />}
    {tab === "memory" && <MemoryPanel room={room} busy={busy} run={run} />}
    {tab === "skills" && <SkillsPanel room={room} busy={busy} run={run} />}
    {tab === "roles" && <RoleList />}
    {tab === "triggers" && <TriggersPanel busy={busy} run={run} />}
    {tab === "fanout" && <FanoutForm room={room} members={members} busy={busy} run={run} />}
  </div>;
}
