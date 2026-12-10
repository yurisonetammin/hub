import { useEffect, useState } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

interface Role { id: string; name: string; prompt?: string; engine?: string | null }

export function RoleList() {
  const { t } = useI18n();
  const [roles, setRoles] = useState<Role[]>([]);
  useEffect(() => { void workbenchAction<Role[]>({ kind: "board", action: { kind: "roles" } }).then(setRoles).catch(() => {}); }, []);
  return <div>
    <h2>{t("workspace.roles")}</h2>
    {roles.map(role => <article key={role.id} className="wb-entry"><strong>{role.name}</strong>{role.engine && <small>{role.engine}</small>}<p>{role.prompt}</p></article>)}
  </div>;
}
