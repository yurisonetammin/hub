import { useEffect, useState } from "react";
import { useI18n } from "../../i18n";
import { pairingQr } from "./qr";
import { remote } from "./remoteApi";
import { RemoteHosts } from "./RemoteHosts";
import { RelaySettings } from "./RelaySettings";
import "./remote.css";

interface Device {id: string; name: string; pairedAt: number}
interface Gateway {enabled: boolean; bind: string; origin?: string; fingerprint?: string; trustFingerprint?: string; certificate?: string; allowHighRisk: boolean; devices: Device[]}
interface Invite {code: string; uri: string; expiresAt: number}
const stopped: Gateway = {enabled:false, bind:"127.0.0.1", allowHighRisk:false, devices:[]};

export default function RemoteConsole({appearance, embedded, room}: {appearance?: string; embedded?: boolean; room?: string}) {
  const {t} = useI18n();
  const [gateway, setGateway] = useState<Gateway>(stopped);
  const [lan, setLan] = useState(false);
  const [address, setAddress] = useState("");
  const [port, setPort] = useState("");
  const [invite, setInvite] = useState<Invite>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [pane, setPane] = useState<"gateway" | "hosts" | "relay">("gateway");
  const run = async (task: () => Promise<unknown>) => {
    setError("");
    setBusy(true);
    try { await task(); } catch (error) { setError(String(error)); } finally { setBusy(false); }
  };
  const update = async (kind: string, fields = {}) => setGateway(await remote<Gateway>(kind,fields));
  useEffect(() => {
    let active = true;
    void remote<Gateway>("status").then(state => { if (active) setGateway(state); }).catch(reason => { if (active) setError(String(reason)); });
    return () => { active = false; };
  }, []);
  useEffect(() => {
    if (!invite) return;
    const timeout = window.setTimeout(() => setInvite(undefined),Math.max(0,invite.expiresAt-Date.now()));
    return () => window.clearTimeout(timeout);
  }, [invite]);
  const download = () => {
    const file = new Blob([gateway.certificate ?? ""],{type:"application/x-pem-file"});
    const href = URL.createObjectURL(file);
    const link = document.createElement("a");
    link.href = href;
    link.download = "agent-hud-gateway-root.crt";
    link.click();
    setTimeout(() => URL.revokeObjectURL(href),1000);
  };
  return <main className="remote-console" data-embedded={embedded ? "true" : "false"} data-theme={appearance}>
    <h1>{t("workspace.remote")}</h1>
    <nav className="wb-stage-tabs">
      {(["gateway","hosts","relay"] as const).map(item =>
        <button type="button" key={item} aria-pressed={pane === item} onClick={() => setPane(item)}>{t("workspace.remote_" + item)}</button>)}
    </nav>
    {error && <p role="alert" className="wb-error">{error}</p>}
    {pane === "gateway" && <section>
      <p>{t(gateway.enabled ? "workspace.remote_enabled" : "workspace.remote_off")}</p>
      {gateway.enabled ? <>
        <p>{t("workspace.remote_bind", {bind:gateway.bind})}</p>
        <code>{gateway.origin}</code>
        <label>{t("workspace.remote_fingerprint")}<code className="remote-value">{gateway.fingerprint}</code></label>
        <label>{t("workspace.remote_trust_fingerprint")}<code className="remote-value">{gateway.trustFingerprint}</code></label>
        <p>{t("workspace.remote_trust")}</p>
        <div className="remote-actions">
          <button type="button" onClick={download}>{t("workspace.remote_certificate")}</button>
          <button type="button" disabled={busy} onClick={() => void run(async () => {
            setInvite(await remote<Invite>("issue"));
          })}>{t("workspace.remote_issue")}</button>
          <button type="button" disabled={busy} onClick={() => void run(async () => {
            await update("stop"); setInvite(undefined);
          })}>{t("workspace.remote_disable")}</button>
        </div>
        <label className="remote-checkbox"><input type="checkbox" disabled={busy} checked={gateway.allowHighRisk}
          onChange={event => void run(() => update("risk",{allow:event.target.checked}))} />{t("workspace.remote_high_risk_setting")}</label>
        {invite && <article className="remote-invite">
          <svg aria-label={t("workspace.remote_pair_code")} role="img" viewBox="0 0 57 57" shapeRendering="crispEdges">
            <rect width="57" height="57" fill="#fff" /><path d={pairingQr(invite.uri)} fill="#151c20" />
          </svg>
          <div>
            <strong>{t("workspace.remote_pair_code")}</strong>
            <p><code>{invite.code}</code></p>
            <time>{new Date(invite.expiresAt).toLocaleTimeString()}</time>
            <button type="button" onClick={() => void run(() => navigator.clipboard.writeText(invite.uri))}>{t("workspace.remote_copy_link")}</button>
          </div>
        </article>}
      </> : <form onSubmit={event => {
        event.preventDefault();
        void run(() => update("start",{lan,address:lan ? address.trim() : null,port:port ? Number(port) : null}));
      }}>
        <label>{t("workspace.remote_bind_mode")}<select value={lan ? "lan" : "local"} onChange={event => setLan(event.target.value === "lan")}>
          <option value="local">{t("workspace.remote_loopback")}</option>
          <option value="lan">{t("workspace.remote_lan")}</option>
        </select></label>
        {lan && <label>{t("workspace.remote_interface")}<input value={address} placeholder="192.168.1.20" required onChange={event => setAddress(event.target.value)} /></label>}
        <label>{t("workspace.remote_port")}<input type="number" min="1" max="65535" value={port} onChange={event => setPort(event.target.value)} /></label>
        <button disabled={busy}>{t("workspace.remote_enable")}</button>
      </form>}
      <h2>{t("workspace.remote_devices")}</h2>
      {gateway.devices.map(device => <article key={device.id}>
        <strong>{device.name}</strong>
        <time>{new Date(device.pairedAt).toLocaleString()}</time>
        <button type="button" disabled={busy} onClick={() => void run(() => update("revoke",{device:device.id}))}>{t("workspace.remote_revoke")}</button>
      </article>)}
      {gateway.devices.length > 0 && <button type="button" disabled={busy} onClick={() => void run(async () => {
        await update("revoke",{device:null}); setInvite(undefined);
      })}>{t("workspace.remote_revoke_all")}</button>}
      <button type="button" disabled={busy} onClick={() => void run(() => update("status"))}>{t("workspace.refresh")}</button>
    </section>}
    {pane === "hosts" && <RemoteHosts key={room} room={room} run={run} busy={busy} />}
    {pane === "relay" && <RelaySettings run={run} busy={busy} />}
  </main>;
}
