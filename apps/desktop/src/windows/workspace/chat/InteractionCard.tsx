import { Check, X } from "lucide-react";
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
  const tag = kind === "command" ? "Bash" : kind === "file_change" ? "File" : kind === "plan" ? "Plan" : kind === "question" ? "Question" : "Permissions";

  return <div className="wb-approval-wrap">
    <div className="wb-approval-card" role="group" data-risk={approval.high_risk ? "high" : "normal"} data-kind={kind}>
      <div className="wb-approval-head">
        <span className="wb-approval-tag">{tag}</span>
        {approval.high_risk && <span className="wb-approval-risk">{risk}</span>}
        <span>{t("workspace.approval_title")}</span>
      </div>
      <pre className="wb-approval-cmd">{approval.description}</pre>

      {kind === "question" && <>
        <textarea aria-label={t("workspace.question_send")} placeholder={t("workspace.question_send")} value={text} onChange={event => setText(event.target.value)} />
        <div className="wb-approval-foot">
          <button type="button" className="wb-btn-deny" disabled={disabled} onClick={() => send("approval", { accept: false })}><X size={14} />{deny}</button>
          <button type="button" className="wb-btn-allow" disabled={disabled || !text.trim()} onClick={() => send("answer_question", { answers: { text } })}><Check size={14} />{t("workspace.question_send")}</button>
        </div>
      </>}

      {kind === "plan" && <>
        <textarea aria-label={t("workspace.plan_feedback")} placeholder={t("workspace.plan_feedback")} value={text} onChange={event => setText(event.target.value)} />
        <div className="wb-approval-foot">
          <button type="button" className="wb-btn-deny" disabled={disabled} onClick={() => send("decide_plan", { accept: false, feedback: text || null })}><X size={14} />{t("workspace.plan_reject")}</button>
          <button type="button" className="wb-btn-allow" disabled={disabled} onClick={() => send("decide_plan", { accept: true, feedback: text || null })}><Check size={14} />{t("workspace.plan_accept")}</button>
        </div>
      </>}

      {kind === "permissions" && <div className="wb-approval-foot">
        <button type="button" className="wb-btn-deny" disabled={disabled} onClick={() => send("approval", { accept: false })}><X size={14} />{deny}</button>
        <div className="wb-actions">
          <button type="button" disabled={disabled} onClick={() => send("grant_permissions", { permissions: approval.permissions ?? {}, scope: "turn" })}>{allow} · {t("workspace.scope_turn")}</button>
          <button type="button" className="wb-btn-allow" disabled={disabled} onClick={() => send("grant_permissions", { permissions: approval.permissions ?? {}, scope: "session" })}><Check size={14} />{allow} · {t("workspace.scope_session")}</button>
        </div>
      </div>}

      {kind === "elicitation" && <>
        <textarea aria-label={t("workspace.question_send")} placeholder={t("workspace.question_send")} value={text} onChange={event => setText(event.target.value)} />
        <div className="wb-approval-foot">
          <button type="button" className="wb-btn-deny" disabled={disabled} onClick={() => send("answer_elicitation", { action: "decline", content: null })}><X size={14} />{deny}</button>
          <button type="button" className="wb-btn-allow" disabled={disabled} onClick={() => send("answer_elicitation", { action: "accept", content: text ? { text } : null })}><Check size={14} />{allow}</button>
        </div>
      </>}

      {["command", "file_change"].includes(kind) && <>
        <details className="wb-denial"><summary>{t("workspace.denial_reason")}</summary>
          <input aria-label={t("workspace.denial_reason")} placeholder={t("workspace.denial_reason")} maxLength={1000} value={text} onChange={event => setText(event.target.value)} />
        </details>
        <div className="wb-approval-foot">
          <button type="button" className="wb-btn-deny" disabled={disabled} onClick={() => send("approval", { accept: false, reason: text })}><X size={14} />{deny}</button>
          <div className="wb-actions">
            {approval.remember && !approval.high_risk && (["chat", "project"] as const).map(remember =>
              <button key={remember} type="button" disabled={disabled} onClick={() => send("approval", { accept: true, remember })}>{t("workspace.allow_" + remember)}</button>)}
            {approval.allow && <button type="button" className="wb-btn-allow" disabled={disabled} onClick={() => send("approval", { accept: true })}><Check size={14} />{allow}</button>}
          </div>
        </div>
      </>}
    </div>
  </div>;
}
