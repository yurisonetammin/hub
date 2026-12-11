import { useState } from "react";
import { useI18n } from "../../../i18n";

export interface ApprovalCard {
  token: string;
  description: string;
  allow: boolean;
  high_risk?: boolean;
  remember?: boolean;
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
    {["command", "file_change"].includes(kind) && <>
      <input aria-label={t("workspace.denial_reason")} placeholder={t("workspace.denial_reason")} maxLength={1000} value={text} onChange={event => setText(event.target.value)} />
      <button type="button" disabled={disabled} onClick={() => send("approval", { accept: false, reason: text })}>{deny}</button>
      {approval.allow && <button type="button" disabled={disabled} onClick={() => send("approval", { accept: true })}>{allow}</button>}
      {approval.remember && !approval.high_risk && (["chat", "project"] as const).map(remember =>
        <button key={remember} type="button" disabled={disabled} onClick={() => send("approval", { accept: true, remember })}>{t("workspace.allow_" + remember)}</button>)}
    </>}
  </div>;
}
