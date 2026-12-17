import { useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowUpRight, MessageCircle, ScrollText, X } from "lucide-react";
import { api } from "../api";
import { useI18n } from "../i18n";
import type {
  ApprovalAnswer, ApprovalDecision, ApprovalQuestion, ApprovalRequest, HudSnapshot, ReplyPreview, SessionView,
} from "../types";
import { AgentIcon, getAgentMeta } from "./AgentBadge";
import { ApprovalCard } from "./ApprovalCard";
import { uniqueBy } from "./statistics/approvalInput";

const primary = "rounded-lg bg-sky-400 px-2.5 py-1.5 font-semibold text-slate-950 hover:bg-sky-300 disabled:opacity-40";
const secondary = "rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-slate-200 hover:border-slate-500 disabled:opacity-40";
const textControl = "w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-slate-100 placeholder:text-slate-500 focus:border-sky-400 focus:outline-none";

export function InteractionCards({
  snapshot, onJump, onError,
}: {
  snapshot: HudSnapshot;
  onJump: (sessionId: string) => Promise<boolean>;
  onError: (error: string) => void;
}) {
  const { t } = useI18n();
  // A client may resend the same event; each request and receipt shows once.
  const approvals = uniqueBy(snapshot.approvals, (approval) => approval.id);
  const replies = snapshot.sessions.flatMap((session) =>
    session.reply_preview && !session.reply_preview.dismissed
      ? [{ session, reply: session.reply_preview }] : [],
  ).sort((a, b) => b.reply.completed_at_ms - a.reply.completed_at_ms);
  const receipts = uniqueBy(snapshot.native_receipts ?? [], (receipt) => receipt.id).slice(0, 4);

  return (
    <>
      {approvals.length > 0 && (
        <section className="space-y-2" aria-label={t("interaction.requests")}>
          <h2 className="text-[11px] font-semibold uppercase tracking-wider text-amber-300">
            {t("live.pending_title", { count: approvals.length })}
          </h2>
          {approvals.map((approval) => <RequestCard key={approval.id} approval={approval} />)}
        </section>
      )}
      {replies.length > 0 && (
        <section className="space-y-2" aria-label={t("interaction.new_reply")}>
          {replies.slice(0, 3).map(({ session, reply }) => (
            <CompletionCard key={reply.id} session={session} reply={reply} onJump={onJump} onError={onError} />
          ))}
        </section>
      )}
      {receipts.length > 0 && (
        <ul aria-live="polite" className="space-y-1 text-[11px]">
          {receipts.map((receipt) => (
            <li key={receipt.id} className={
              "rounded-md border border-slate-700/70 bg-slate-900/85 px-2 py-1 "
              + (receipt.state === "confirmed" ? "text-emerald-300" : "text-amber-200")
            }>
              {getAgentMeta(receipt.agent).label} · {t(`interaction.receipt_${receipt.state}`)}
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

function RequestCard({ approval }: { approval: ApprovalRequest }) {
  const { t } = useI18n();
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const inFlight = useRef(false);

  const resolve = async (decision: ApprovalDecision) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setSubmitting(true);
    setError(null);
    try {
      const action = decision.kind === "allow_once" ? "allow_once"
        : decision.kind === "deny" ? "deny"
        : decision.kind === "approve_plan" ? "approve_plan"
        : decision.kind === "keep_planning" ? "keep_planning"
        : null;
      const fields = decision.kind === "deny" ? { reason: decision.reason ?? "" }
        : decision.kind === "approve_plan" ? { accept_edits: decision.accept_edits }
        : decision.kind === "keep_planning" ? { message: decision.message }
        : undefined;
      if (!action) {
        if (await api.resolveApproval(approval.id, decision)) return;
        setError(t("interaction.request_changed"));
      } else {
        const result = await api.attentionDecide(`hook:${approval.id}`, 0, `hook:${approval.id}:${action}`, action, fields);
        if (result.phase === "sent" || result.replay) return;
        setError(t(result.phase === "unknown" ? "interaction.receipt_uncertain" : "interaction.receipt_failed"));
        inFlight.current = false;
        setSubmitting(false);
        return;
      }
    } catch (err) {
      setError(String(err));
    }
    inFlight.current = false;
    setSubmitting(false);
  };

  const interaction = approval.interaction;
  let controls: ReactNode;
  if (interaction?.kind === "question") {
    controls = (
      <RequestFrame approval={approval} kind="question">
        <QuestionForm questions={interaction.questions} onResolve={resolve} />
      </RequestFrame>
    );
  } else if (interaction?.kind === "plan") {
    controls = (
      <RequestFrame approval={approval} kind="plan">
        <PlanForm plan={interaction.plan} onResolve={resolve} />
      </RequestFrame>
    );
  } else {
    controls = <ApprovalCard approval={approval} onResolve={(_id, decision) => void resolve(decision)} />;
  }

  return (
    <fieldset disabled={submitting} className="min-w-0 space-y-1">
      {controls}
      {error && <p role="alert" className="text-[11px] text-rose-300">{error}</p>}
    </fieldset>
  );
}

function RequestFrame({
  approval, kind, children,
}: { approval: ApprovalRequest; kind: "question" | "plan"; children: ReactNode }) {
  const { t } = useI18n();
  const [now, setNow] = useState(Date.now);
  const hasDeadline = approval.expires_at_ms > 0;
  useEffect(() => {
    if (!hasDeadline) return;
    const timer = window.setInterval(() => setNow(Date.now()), 1_000);
    return () => window.clearInterval(timer);
  }, [hasDeadline]);
  const meta = getAgentMeta(approval.agent);
  const Icon = kind === "question" ? MessageCircle : ScrollText;
  const seconds = Math.max(0, Math.ceil((approval.expires_at_ms - now) / 1_000));

  return (
    <article className="prism-card space-y-2" data-tone="amber">
      <header className="flex flex-wrap items-center gap-x-2 gap-y-1">
        <span className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 ${meta.badgeBg} ${meta.badgeText}`}>
          <AgentIcon agent={approval.agent} size={12} />{meta.label}
        </span>
        <h3 className="inline-flex items-center gap-1 text-xs font-semibold text-sky-200">
          <Icon className="h-3.5 w-3.5" />{t(`interaction.${kind}`)}
        </h3>
        <span className="ml-auto tabular-nums text-slate-400">
          {hasDeadline ? t("approval.fallback_countdown", { secs: seconds }) : t("approval.waiting_for_client")}
        </span>
      </header>
      {approval.cwd && <p className="truncate text-slate-400" title={approval.cwd}>{approval.cwd}</p>}
      {children}
    </article>
  );
}

type Resolve = (decision: ApprovalDecision) => Promise<void>;
type QuestionDraft = { selected: string[]; custom: string; skipped: boolean };
const emptyDraft: QuestionDraft = { selected: [], custom: "", skipped: false };

function QuestionForm({ questions, onResolve }: { questions: ApprovalQuestion[]; onResolve: Resolve }) {
  const { t } = useI18n();
  const [drafts, setDrafts] = useState(() => new Map<string, QuestionDraft>());
  const draftFor = (key: string) => drafts.get(key) ?? emptyDraft;
  const setDraft = (key: string, change: Partial<QuestionDraft>) => {
    setDrafts((previous) => new Map(previous).set(key, { ...(previous.get(key) ?? emptyDraft), ...change }));
  };
  const complete = questions.every(({ key }) => {
    const draft = draftFor(key);
    return draft.skipped || draft.selected.length > 0 || draft.custom.trim().length > 0;
  });
  const submit = () => {
    const answers = questions.flatMap((question): [string, ApprovalAnswer][] => {
      const draft = draftFor(question.key);
      if (draft.skipped) return [];
      return [[question.key, {
        selected: question.options.map(({ label }) => label).filter((label) => draft.selected.includes(label)),
        custom: draft.custom.trim() || null,
      }]];
    });
    void onResolve({ kind: "answer", answers: Object.fromEntries(answers) });
  };

  return (
    <form className="space-y-2" onSubmit={(event) => { event.preventDefault(); if (complete) submit(); }}>
      {questions.map((question) => {
        const draft = draftFor(question.key);
        return (
          <div key={question.key} className="space-y-1 rounded-lg border border-slate-700 bg-slate-950/80 p-2">
            <fieldset disabled={draft.skipped} className="space-y-1">
              <legend className="font-semibold text-slate-100">{question.question}</legend>
              {question.header && <p className="text-slate-400">{question.header}</p>}
              {question.options.map((option) => (
                <label key={option.label} className="flex cursor-pointer items-start gap-1.5 rounded p-1 hover:bg-slate-800">
                  <input
                    type={question.multi_select ? "checkbox" : "radio"}
                    name={question.key}
                    checked={draft.selected.includes(option.label)}
                    className="mt-0.5 accent-sky-400"
                    onChange={(event) => setDraft(question.key, question.multi_select
                      ? { selected: event.target.checked
                        ? [...draft.selected, option.label]
                        : draft.selected.filter((label) => label !== option.label) }
                      : { selected: [option.label], custom: "" })}
                  />
                  <span>{option.label}{option.description && (
                    <span className="block text-slate-400">{option.description}</span>
                  )}</span>
                </label>
              ))}
              <input
                type="text"
                value={draft.custom}
                maxLength={4_096}
                onChange={(event) => setDraft(question.key, {
                  custom: event.target.value, selected: question.multi_select ? draft.selected : [],
                })}
                placeholder={t("interaction.custom_answer")}
                aria-label={t("interaction.custom_answer")}
                className={textControl}
              />
            </fieldset>
            <label className="inline-flex cursor-pointer items-center gap-1.5 p-1 text-slate-300">
              <input type="checkbox" checked={draft.skipped} className="accent-sky-400"
                onChange={(event) => setDraft(question.key, { skipped: event.target.checked })} />
              {t("interaction.skip_question")}
            </label>
          </div>
        );
      })}
      <div className="flex flex-wrap items-center gap-1.5">
        <button className={primary} type="submit" disabled={!complete}>{t("interaction.send_answers")}</button>
        <LeaveButton onResolve={onResolve} />
      </div>
    </form>
  );
}

function PlanForm({ plan, onResolve }: { plan: string; onResolve: Resolve }) {
  const { t } = useI18n();
  const [feedback, setFeedback] = useState("");
  return (
    <>
      <pre className="hud-scroll max-h-56 overflow-auto whitespace-pre-wrap break-words rounded-lg border border-slate-700 bg-slate-950/80 p-2 font-sans">
        {plan}
      </pre>
      <div className="flex flex-wrap gap-1.5">
        <button className={primary} type="button" onClick={() => void onResolve({ kind: "approve_plan", accept_edits: false })}>
          {t("interaction.approve_plan")}
        </button>
        <button className={secondary} type="button" onClick={() => void onResolve({ kind: "approve_plan", accept_edits: true })}>
          {t("interaction.accept_edits")}
        </button>
      </div>
      <textarea value={feedback} rows={2} maxLength={4_096} className={textControl}
        placeholder={t("interaction.plan_feedback")} aria-label={t("interaction.plan_feedback")}
        onChange={(event) => setFeedback(event.target.value)} />
      <div className="flex flex-wrap gap-1.5">
        <button className={secondary} type="button" onClick={() => void onResolve({ kind: "keep_planning", message: feedback.trim() })}>
          {t("interaction.keep_planning")}
        </button>
        <LeaveButton onResolve={onResolve} />
      </div>
    </>
  );
}

function LeaveButton({ onResolve }: { onResolve: Resolve }) {
  const { t } = useI18n();
  return (
    <button className={secondary} type="button" onClick={() => void onResolve({ kind: "fallback" })}>
      {t("interaction.leave_in_client")}
    </button>
  );
}

function CompletionCard({ session, reply, onJump, onError }: {
  session: SessionView;
  reply: ReplyPreview;
  onJump: (id: string) => Promise<boolean>;
  onError: (error: string) => void;
}) {
  const { t } = useI18n();
  const dismiss = async () => {
    try {
      await api.dismissReplyPreview(session.id, reply.id);
    } catch (error) {
      onError(String(error));
    }
  };

  return (
    <article className="prism-card" data-tone="green">
      <header className="prism-meta">
        <AgentIcon agent={session.agent} size={17} />
        <strong>{getAgentMeta(session.agent).label}</strong>
        <span className="prism-state">{t("interaction.new_reply")}</span>
      </header>
      {session.title && <h3>{session.title}</h3>}
      <p className="prism-summary hud-scroll max-h-32 overflow-auto whitespace-pre-wrap">{reply.text}</p>
      <footer className="prism-actions">
        <button type="button" onClick={() => void dismiss()} title={t("interaction.dismiss_reply")}>
          <X size={14}/>{t("attention.mark_read")}
        </button>
        <button type="button" className="prism-link" onClick={async () => {
          if (await onJump(session.id)) await dismiss();
        }}>{t("interaction.return_to_session")}<ArrowUpRight size={14}/></button>
      </footer>
    </article>
  );
}
