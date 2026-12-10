import { useEffect, useRef, useState } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";
import "./terminal.css";

export function TerminalDock({ room }: { room: string }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const [session, setSession] = useState("");
  const host = useRef<HTMLDivElement>(null);
  const seen = useRef(0);
  useEffect(() => {
    if (!open || !session || !host.current) return;
    let disposed = false;
    let term: { dispose: () => void; write: (data: string) => void; reset: () => void; onData: (cb: (data: string) => void) => void } | null = null;
    const node = host.current;
    void (async () => {
      const [{ Terminal }, { FitAddon }] = await Promise.all([import("@xterm/xterm"), import("@xterm/addon-fit")]);
      await import("@xterm/xterm/css/xterm.css");
      if (disposed) return;
      const fit = new FitAddon();
      const created = new Terminal({ convertEol: true, fontSize: 13, cursorBlink: true });
      created.loadAddon(fit);
      created.open(node);
      fit.fit();
      created.onData(data => { void workbenchAction({ kind: "terminal", action: { kind: "write", id: session, data } }); });
      term = created;
      void workbenchAction({ kind: "terminal", action: { kind: "resize", id: session, cols: created.cols, rows: created.rows } });
    })();
    const timer = window.setInterval(() => {
      void workbenchAction<{ output: string; cursor: number; reset?: boolean }>({ kind: "terminal", action: { kind: "read", id: session, cursor: seen.current } }).then(result => {
        if (result.reset) term?.reset();
        if (result.output) term?.write(result.output);
        if (typeof result.cursor === "number") seen.current = result.cursor;
      }).catch(() => {});
    }, 400);
    return () => { disposed = true; window.clearInterval(timer); term?.dispose(); };
  }, [open, session]);
  return <section className="wb-terminal">
    <div className="wb-stage-bar">
      <strong>{t("workspace.terminal_title")}</strong>
      {!session ? <button type="button" onClick={() => void workbenchAction<{ id: string }>({ kind: "terminal", action: { kind: "open", room, cwd: "" } }).then(result => { setSession(result.id); setOpen(true); seen.current = 0; })}>{t("workspace.terminal_open")}</button>
        : <button type="button" onClick={() => { setOpen(value => !value); }}>{open ? t("workspace.done") : t("workspace.terminal_open")}</button>}
      {session && <button type="button" onClick={() => void workbenchAction({ kind: "terminal", action: { kind: "close", id: session } }).then(() => { setSession(""); setOpen(false); })}>{t("workspace.terminal_close")}</button>}
    </div>
    {open && <div ref={host} className="wb-terminal-host" />}
  </section>;
}
