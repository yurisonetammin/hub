import { useState } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

interface Item { number: number; title: string; url: string }

export function GitHubPanel({ room, busy, run }: { room: string; busy: boolean; run: (job: () => Promise<void>) => void }) {
  const { t } = useI18n();
  const [items, setItems] = useState<{issues: Item[]; pulls: Item[]} | null>(null);
  const [started, setStarted] = useState<Record<number, string>>({});
  return <div>
    <h2>GitHub</h2>
    <button type="button" disabled={busy} onClick={() => run(async () => {
      setItems(await workbenchAction({ kind: "github", action: {kind: "list", room} }));
    })}>{t("workspace.refresh")}</button>
    {items && <>
      <h3>{t("workspace.github_issues")}</h3>
      {items.issues.map(issue => <article className="wb-entry" key={issue.number}>
        <strong>#{issue.number} {issue.title}</strong>
        <button type="button" disabled={busy || Boolean(started[issue.number])} onClick={() => run(async () => {
          const result = await workbenchAction<{ path: string }>({kind: "github", action: {kind: "start_issue", room, number: issue.number}});
          setStarted(current => ({...current, [issue.number]: result.path}));
        })}>{t("workspace.github_start")}</button>
        {started[issue.number] && <p>{started[issue.number]}</p>}
      </article>)}
      <h3>{t("workspace.github_pulls")}</h3>
      {items.pulls.map(pull => <article className="wb-entry" key={pull.number}><strong>#{pull.number} {pull.title}</strong></article>)}
    </>}
  </div>;
}
