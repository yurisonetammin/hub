import { useEffect, useState } from "react";
import { useI18n } from "../../../i18n";
import { workbenchAction } from "../workspaceApi";

interface Rule {
  id?: string; name: string; bot: string; prompt: string; enabled: boolean | number; next?: number;
  spec: { cron: string; cooldown_secs: number; daily_max: number }
}
interface History { id: string; name: string; status: string; at: number; detail?: string }
const blank: Rule = { name: "", bot: "", prompt: "", enabled: true, spec: { cron: "0 9 * * *", cooldown_secs: 60, daily_max: 1 } };

export function TriggersPanel({room, busy, run}: {room: string; busy: boolean; run: (job: () => Promise<void>) => void}) {
  const {t} = useI18n();
  const [rule, setRule] = useState<Rule>(blank);
  const [data, setData] = useState<{rules: Rule[]; members: {id: string; name: string}[]; history: History[]}>({rules: [], members: [], history: []});
  const call = (kind: string, fields = {}) => workbenchAction<typeof data>({kind: "trigger", action: {kind, room, ...fields}});
  useEffect(() => {
    let active = true;
    const refresh = () => void call("list").then(result => { if (active) setData(result); }).catch(() => {});
    refresh();
    const timer = window.setInterval(refresh, 3000);
    return () => { active = false; window.clearInterval(timer); };
  }, [room]);
  return <div>
    <h2>{t("workspace.triggers")}</h2>
    <p>{t("workspace.trigger_target")}</p>
    {data.rules.map(item => <article className="wb-entry" key={item.id}>
      <strong>{item.name}</strong> <code>{item.spec.cron}</code>
      {Boolean(item.enabled) && item.next && <time>{new Date(item.next * 1000).toLocaleString()}</time>}
      <button type="button" disabled={busy} onClick={() => setRule({...item, spec: {...blank.spec, ...item.spec}})}>{t("workspace.trigger_edit")}</button>
      <button type="button" disabled={busy} onClick={() => run(async () => {
        setData(await call("delete", {id: item.id}));
        if (rule.id === item.id) setRule(blank);
      })}>{t("workspace.trigger_delete")}</button>
    </article>)}
    <form className="wb-stage-form" onSubmit={event => {
      event.preventDefault();
      run(async () => { setData(await call("save", {...rule, enabled: Boolean(rule.enabled)})); setRule(blank); });
    }}>
      <input aria-label={t("workspace.trigger_name")} placeholder={t("workspace.trigger_name")} value={rule.name} required maxLength={80} onChange={event => setRule({...rule, name: event.target.value})} />
      <select aria-label={t("workspace.conversation")} value={rule.bot} required onChange={event => setRule({...rule, bot: event.target.value})}>
        <option value="">{t("workspace.conversation")}</option>
        {data.members.map(bot => <option key={bot.id} value={bot.id}>{bot.name}</option>)}
      </select>
      <label>{t("workspace.trigger_cron_utc")}<input value={rule.spec.cron} required onChange={event => setRule({...rule, spec: {...rule.spec, cron: event.target.value}})} /></label>
      <label>{t("workspace.trigger_cooldown")}<input type="number" min={60} max={86400} required value={rule.spec.cooldown_secs} onChange={event => setRule({...rule, spec: {...rule.spec, cooldown_secs: Number(event.target.value)}})} /></label>
      <label>{t("workspace.trigger_daily")}<input type="number" min={1} max={1440} required value={rule.spec.daily_max} onChange={event => setRule({...rule, spec: {...rule.spec, daily_max: Number(event.target.value)}})} /></label>
      <textarea aria-label={t("workspace.task_prompt")} value={rule.prompt} required maxLength={12000} onChange={event => setRule({...rule, prompt: event.target.value})} />
      <label><input type="checkbox" checked={Boolean(rule.enabled)} onChange={event => setRule({...rule, enabled: event.target.checked})} />{t("workspace.trigger_enabled")}</label>
      <button disabled={busy}>{t("workspace.trigger_save")}</button>
      {rule.id && <button type="button" onClick={() => setRule(blank)}>{t("workspace.done")}</button>}
    </form>
    {data.history.map(item => <article className="wb-entry" key={item.id}>
      <strong>{item.name}</strong> <small>{new Date(item.at).toLocaleString()} · {t("workspace.status_" + item.status)}</small>
      {item.detail && <p>{item.detail}</p>}
    </article>)}
  </div>;
}
