import { useState } from "react";
import { useI18n } from "../../../i18n";
import { GitHubPanel } from "./GitHubPanel";
import { FanoutForm } from "./FanoutForm";
import { MemoryPanel } from "./MemoryPanel";
import { NotesDrawer } from "./NotesDrawer";
import { RoleList } from "./RoleList";
import { SkillsPanel } from "./SkillsPanel";
import { TriggersPanel } from "./TriggersPanel";

const tabs = ["notes", "memory", "skills", "roles", "triggers", "fanout", "github"] as const;

export function ToolsDrawer({ room, members, busy, run }: {
  room: string;
  members: { id: string; name: string; session: string }[];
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
    {tab === "roles" && <RoleList room={room} members={members} busy={busy} run={run} />}
    {tab === "triggers" && <TriggersPanel key={room} room={room} busy={busy} run={run} />}
    {tab === "github" && <GitHubPanel key={room} room={room} busy={busy} run={run} />}
    {tab === "fanout" && <FanoutForm key={room} room={room} members={members.filter(member => member.session.startsWith("managed:"))} busy={busy} run={run} />}
  </div>;
}
