import { useState } from "react";
import { useI18n } from "../../../i18n";

export interface ApprovalCard {
  token: string;
  description: string;
  allow: boolean;
  high_risk?: boolean;
  kind?: string;
  permissions?: Record<string, unknown>;
}

export function InteractionCard({ approval, disabled, risk, allow, deny, onSubmit }: {
  approval: ApprovalCard;
  disabled: boolean;
  risk: string;
  allow: string;
  deny: string;
  onSubmit: (kind: string, fields: Record<string, unknown>) => void;
}) {
  const { t } = useI18n();
  const [text, setText] = useState("");
  const kind = approval.kind ?? "command";
  const send = (action: string, fields: Record<string, unknown>) => onSubmit(action, { token: approval.token, ...fields });
  return <div className="wb-stage-form wb-approval" role="group" data-risk={approval.high_risk ? "high" : "normal"} data-kind={kind}>
    <div>
      {approval.high_risk && <strong className="wb-risk">{risk}</strong>}
      <p>{approval.description}</p>
    </div>
    {kind === "question" && <>
      <textarea aria-label={t("workspace.question_send")} value={text} onChange={event => setText(event.target.value)} />
      <button type="button" disabled={disabled || !text.trim()} onClick={() => send("answer_question", { answers: { text } })}>{t("workspace.question_send")}</button>
      <button type="button" disabled={disabled} onClick={() => send("approval", { accept: false })}>{deny}</button>
    </>}
    {kind === "plan" && <>
      <textarea aria-label={t("workspace.plan_feedback")} value={text} onChange={event => setText(event.target.value)} />
      <button type="button" disabled={disabled} onClick={() => send("decide_plan", { accept: true, feedback: text || null })}>{t("workspace.plan_accept")}</button>
      <button type="button" disabled={disabled} onClick={() => send("decide_plan", { accept: false, feedback: text || null })}>{t("workspace.plan_reject")}</button>
    </>}
    {kind === "permissions" && <>
      <button type="button" disabled={disabled} onClick={() => send("grant_permissions", { permissions: approval.permissions ?? {}, scope: "turn" })}>{allow} · {t("workspace.scope_turn")}</button>
      <button type="button" disabled={disabled} onClick={() => send("grant_permissions", { permissions: approval.permissions ?? {}, scope: "session" })}>{t("workspace.scope_session")}</button>
      <button type="button" disabled={disabled} onClick={() => send("approval", { accept: false })}>{deny}</button>
    </>}
    {kind === "elicitation" && <>
      <textarea aria-label={t("workspace.question_send")} value={text} onChange={event => setText(event.target.value)} />
      <button type="button" disabled={disabled} onClick={() => send("answer_elicitation", { action: "accept", content: text ? { text } : null })}>{allow}</button>
      <button type="button" disabled={disabled} onClick={() => send("answer_elicitation", { action: "decline", content: null })}>{deny}</button>
    </>}
    {kind !== "question" && kind !== "plan" && kind !== "permissions" && kind !== "elicitation" && (approval.allow ? [false, true] : [false]).map(accept =>
      <button key={String(accept)} type="button" disabled={disabled} onClick={() => send("approval", { accept })}>{accept ? allow : deny}</button>)}
  </div>;
}
