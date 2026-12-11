import { useEffect, useState } from "react";
import { useI18n } from "../../i18n";
import { remote, type Run } from "./remoteApi";

interface Host { id: string; name: string; target: string; port: number; status: string; lastSeen?: number }
interface Project { id: string; name: string; host: string; path: string; rooms: string[] }
interface Hosts { hosts: Host[]; projects: Project[] }
interface Inspection { branch: string; stat: string; status: string; worktrees: string }

export function RemoteHosts({room, run, busy}: {room?: string; run: Run; busy: boolean}) {
  const {t} = useI18n();
  const [data, setData] = useState<Hosts>({hosts:[],projects:[]});
  const [editing, setEditing] = useState<Host>();
  const [name, setName] = useState("");
  const [target, setTarget] = useState("");
  const [port, setPort] = useState(22);
  const [selected, setSelected] = useState("");
  const [path, setPath] = useState("");
  const [result, setResult] = useState<Inspection>();
  const [probe, setProbe] = useState("");
  useEffect(() => {
    let active = true;
    void remote<Hosts>("hosts").then(data => {
      if (!active) return;
      setData(data);
      const linked = data.projects.find(project => room && project.rooms.includes(room));
      if (linked) { setSelected(linked.host); setPath(linked.path); }
    }).catch(() => { if (active) setProbe(t("workspace.remote_failed")); });
    return () => { active = false; };
  }, [room, t]);
  const edit = (host?: Host) => {
    setEditing(host);
    setName(host?.name ?? "");
    setTarget(host?.target ?? "");
    setPort(host?.port ?? 22);
  };
  return <section>
    <h2>{t("workspace.remote_hosts")}</h2>
    <form onSubmit={event => {
      event.preventDefault();
      void run(async () => {
        setData(await remote<Hosts>("add_host",{id:editing?.id,name,target,port}));
        edit();
      });
    }}>
      <label>{t("workspace.remote_pair_name")}<input value={name} maxLength={80} required onChange={event => setName(event.target.value)} /></label>
      <label>{t("workspace.remote_ssh_target")}<input value={target} maxLength={200} required placeholder="dev@gpu-box" onChange={event => setTarget(event.target.value)} /></label>
      <label>{t("workspace.remote_port")}<input type="number" value={port || ""} min="1" max="65535" required onChange={event => setPort(Number(event.target.value))} /></label>
      <button disabled={busy}>{t("workspace.remote_save_host")}</button>
      {editing && <button type="button" onClick={() => edit()}>{t("workspace.done")}</button>}
    </form>
    {data.hosts.map(host => <article key={host.id}>
      <strong>{host.name}</strong><p><code>{host.target}:{host.port}</code> · {t("workspace.remote_host_" + host.status)}</p>
      {host.lastSeen && <time>{new Date(host.lastSeen).toLocaleString()}</time>}
      <div className="remote-actions">
        <button type="button" disabled={busy} onClick={() => edit(host)}>{t("workspace.trigger_edit")}</button>
        <button type="button" disabled={busy} onClick={() => void run(async () => {
          const checked = await remote<{detail:string}>("test_host",{id:host.id});
          setProbe(checked.detail);
          setData(await remote<Hosts>("hosts"));
        })}>{t("workspace.remote_test_host")}</button>
        <button type="button" disabled={busy} onClick={() => void run(async () => {
          setData(await remote<Hosts>("delete_host",{id:host.id}));
          if (selected === host.id) { setSelected(""); setResult(undefined); }
          if (editing?.id === host.id) edit();
        })}>{t("workspace.trigger_delete")}</button>
      </div>
    </article>)}
    {probe && <p role="status">{probe}</p>}
    {data.hosts.length > 0 && <form onSubmit={event => {
      event.preventDefault();
      void run(async () => { setResult(await remote<Inspection>("inspect_host",{id:selected,path})); });
    }}>
      <label>{t("workspace.remote_hosts")}<select value={selected} required onChange={event => {
        setSelected(event.target.value); setResult(undefined);
      }}>
        <option value="">{t("workspace.remote_hosts")}</option>
        {data.hosts.map(host => <option key={host.id} value={host.id}>{host.name}</option>)}
      </select></label>
      <label>{t("workspace.remote_repo_path")}<input value={path} placeholder="/home/dev/project" required onChange={event => setPath(event.target.value)} /></label>
      <button disabled={busy || !selected}>{t("workspace.remote_inspect")}</button>
      {room && <button type="button" disabled={busy || !selected || !path.trim()} onClick={() => void run(async () => {
        setData(await remote<Hosts>("bind_project",{room,host:selected,path}));
      })}>{t("workspace.remote_bind_project")}</button>}
      {room && data.projects.some(project => project.rooms.includes(room)) && <button type="button" disabled={busy}
        onClick={() => void run(async () => { setData(await remote<Hosts>("bind_project",{room,host:null,path:null})); })}>{t("workspace.remote_unbind_project")}</button>}
    </form>}
    {result && <article>
      <strong>{result.branch}</strong>
      <pre>{[result.status,result.stat,result.worktrees].filter(Boolean).join("\n\n")}</pre>
    </article>}
  </section>;
}
