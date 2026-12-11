import { useEffect, useState } from "react";
import { useI18n } from "../../i18n";
import { remote, type Run } from "./remoteApi";

const relay = <T,>(kind: string, fields = {}) => remote<T>("relay",{action:{kind,...fields}});

export function RelaySettings({run,busy}: {run: Run; busy: boolean}) {
  const {t} = useI18n();
  const [endpoint,setEndpoint] = useState("");
  const [enabled,setEnabled] = useState(false);
  const [paired,setPaired] = useState(false);
  const [offer,setOffer] = useState<{id:string; publicKey:string}>();
  const [peer,setPeer] = useState("");
  const [publicKey,setPublicKey] = useState("");
  const [message,setMessage] = useState("");
  const [envelope,setEnvelope] = useState("");
  const [result,setResult] = useState("");
  useEffect(() => {
    let active = true;
    void relay<{endpoint?: string; peer?: string}>("status").then(data => {
      if (active) { setEndpoint(data.endpoint ?? ""); setEnabled(Boolean(data.endpoint)); setPaired(Boolean(data.peer)); }
    }).catch(() => {});
    return () => { active = false; };
  }, []);
  return <section>
    <h2>{t("workspace.remote_relay")}</h2>
    <p>{t("workspace.remote_relay_trust")}</p>
    <form onSubmit={event => {
      event.preventDefault();
      void run(async () => {
        await relay("configure",{endpoint:endpoint.trim() || null});
        setEnabled(Boolean(endpoint.trim())); setPaired(false); setOffer(undefined); setResult("");
      });
    }}>
      <label>{t("workspace.remote_relay_endpoint")}<input type="url" value={endpoint} onChange={event => setEndpoint(event.target.value)} /></label>
      <button disabled={busy}>{t("workspace.remote_relay_save")}</button>
      {enabled && <button type="button" disabled={busy} onClick={() => void run(async () => {
        await relay("configure",{endpoint:null});
        setEndpoint(""); setEnabled(false); setPaired(false); setOffer(undefined);
      })}>{t("workspace.remote_disable")}</button>}
    </form>
    {enabled && <button type="button" disabled={busy} onClick={() => void run(async () => {
      setOffer(await relay("offer")); setPaired(false); setResult("");
    })}>{t("workspace.remote_relay_offer")}</button>}
    {offer && <article className="remote-value"><code>{offer.id}</code><p><code>{offer.publicKey}</code></p></article>}
    {offer && !paired && <form onSubmit={event => {
      event.preventDefault();
      void run(async () => { await relay("pin",{peer,public_key:publicKey.trim()}); setPaired(true); });
    }}>
      <label>{t("workspace.remote_peer_id")}<input required value={peer} onChange={event => setPeer(event.target.value)} /></label>
      <label>{t("workspace.remote_peer_key")}<input required value={publicKey} onChange={event => setPublicKey(event.target.value)} /></label>
      <button disabled={busy}>{t("workspace.remote_pair")}</button>
    </form>}
    {paired && <>
      <label>{t("workspace.message")}<textarea value={message} onChange={event => setMessage(event.target.value)} /></label>
      <div className="remote-actions">
        <button type="button" disabled={busy || !message.trim()} onClick={() => void run(async () => {
          setEnvelope(JSON.stringify(await relay("seal",{payload:message})));
        })}>{t("workspace.remote_seal")}</button>
        <button type="button" disabled={busy || !message.trim()} onClick={() => void run(async () => {
          setResult(JSON.stringify(await relay("exchange",{payload:message}),null,2));
        })}>{t("workspace.remote_exchange")}</button>
      </div>
      <label>{t("workspace.remote_envelope")}<textarea value={envelope} onChange={event => setEnvelope(event.target.value)} /></label>
      <button type="button" disabled={busy || !envelope.trim()} onClick={() => void run(async () => {
        setResult(JSON.stringify(await relay("open",{envelope:JSON.parse(envelope)}),null,2));
      })}>{t("workspace.remote_open_envelope")}</button>
      {result && <pre>{result}</pre>}
    </>}
  </section>;
}
