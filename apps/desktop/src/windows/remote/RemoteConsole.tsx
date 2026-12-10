import { useState } from "react";
import { useI18n } from "../../i18n";
import { workbenchAction } from "../workspace/workspaceApi";
import "./remote.css";

interface Attention { id: string; text?: string; status?: string; kind?: string; bot?: string }
interface Pass { bearer: string; fingerprint: string; enabled: boolean; bind: string }
interface Board extends Pass { authorized?: boolean; attention?: Attention[] }

export default function RemoteConsole({ appearance, embedded }: { appearance?: string; embedded?: boolean }) {
  const { t } = useI18n();
  const [board, setBoard] = useState<Board>({ bearer: "", fingerprint: "", enabled: false, bind: "127.0.0.1" });
  const [error, setError] = useState("");
  const load = async (stop?: string) => {
    setError("");
    const pass = board.bearer ? board : await workbenchAction<Pass>({ kind: "remote", action: { kind: "issue" } });
    const next = await workbenchAction<Board>({ kind: "remote", action: { kind: "guarded", bearer: pass.bearer, fingerprint: pass.fingerprint, stop: stop ?? null } });
    setBoard({ ...pass, ...next, bearer: pass.bearer, fingerprint: pass.fingerprint });
  };
  return <main className="remote-console" data-embedded={embedded ? "true" : "false"} data-theme={appearance}>
    <header>
      <h1>{t("workspace.remote")}</h1>
      <p>{t("workspace.remote_off")}</p>
      <p>{t("workspace.remote_bind", { bind: board.bind || "127.0.0.1" })}</p>
    </header>
    {error && <p role="alert">{error}</p>}
    <button type="button" onClick={() => void load().catch(reason => setError(String(reason)))}>{t("workspace.remote_attention")}</button>
    <section>
      {(board.attention ?? []).map(item => <article key={`${item.kind ?? "task"}-${item.id}`}>
        <strong>{item.bot || item.kind || t("workspace.inbox")}</strong>
        <p>{item.text}</p>
        <small>{item.status}</small>
        {item.kind === "managed_approval" && <button type="button" onClick={() => void load(item.id).catch(reason => setError(String(reason)))}>{t("workspace.remote_stop")}</button>}
      </article>)}
    </section>
  </main>;
}
