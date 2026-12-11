import { useEffect, useState } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

interface Role { id: string; name: string; prompt?: string; engine?: string | null }

interface Member { id: string; name: string; roleId?: string | null }

export function RoleList({ room, members, busy, run }: { room: string; members: Member[]; busy: boolean; run: (job: () => Promise<void>) => void }) {
  const { t } = useI18n();
  const [roles, setRoles] = useState<Role[]>([]);
  useEffect(() => { void workbenchAction<Role[]>({ kind: "board", action: { kind: "roles" } }).then(setRoles).catch(() => {}); }, []);
  return <div>
    <h2>{t("workspace.roles")}</h2>
    {members.map(member => <form key={member.id + member.name + member.roleId} className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      const values = new FormData(event.currentTarget);
      run(async () => { await workbenchAction({ kind: "board", action: { kind: "update_member", room, bot: member.id,
        name: values.get("name"), role: values.get("role") || null } }); });
    }}>
      <input name="name" aria-label={t("workspace.bot_name")} defaultValue={member.name} maxLength={64} required />
      <select name="role" aria-label={t("workspace.roles")} defaultValue={member.roleId ?? ""}>
        <option value="">{t("workspace.no_role")}</option>
        {roles.map(role => <option key={role.id} value={role.id}>{role.name}</option>)}
      </select>
      <button disabled={busy}>{t("workspace.save_member")}</button>
      <button type="button" disabled={busy} onClick={() => run(async () => {
        await workbenchAction({ kind: "board", action: { kind: "archive_member", room, bot: member.id } });
      })}>{t("workspace.archive_member")}</button>
    </form>)}
    {roles.map(role => <article key={role.id} className="wb-entry"><strong>{role.name}</strong>{role.engine && <small>{role.engine}</small>}<p>{role.prompt}</p></article>)}
  </div>;
}
