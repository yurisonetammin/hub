import type { AgentKind, RiskLevel, RuleScope } from "./types";

export type ApprovalOutcome =
  | "allowed_once"
  | "always_allowed"
  | "auto_allowed_rule"
  | "denied"
  | "timed_out_fallback"
  | "manual_fallback";

export interface ReplyPreview {
  id: string;
  text: string;
  completed_at_ms: number;
  dismissed: boolean;
}

export interface ApprovalQuestion {
  key: string;
  question: string;
  header: string | null;
  options: { label: string; description: string | null }[];
  multi_select: boolean;
}

export interface ApprovalAnswer {
  selected: string[];
  custom?: string | null;
}

export type ApprovalInteraction =
  | { kind: "tool" }
  | { kind: "question"; questions: ApprovalQuestion[] }
  | { kind: "plan"; plan: string };

export interface ApprovalRequest {
  id: string;
  session_id: string;
  agent: AgentKind;
  cwd: string | null;
  tool_name: string;
  summary: string;
  raw_args: unknown;
  risk_level: RiskLevel;
  risk_reason: string | null;
  created_at_ms: number;
  expires_at_ms: number;
  interaction?: ApprovalInteraction;
  allows_session_rule?: boolean | null;
}

export type ApprovalDecision =
  | { kind: "allow_once" }
  | { kind: "always_allow_session" }
  | { kind: "deny"; reason?: string | null }
  | { kind: "answer"; answers: Record<string, ApprovalAnswer> }
  | { kind: "approve_plan"; accept_edits: boolean }
  | { kind: "keep_planning"; message: string }
  | { kind: "fallback" };

export interface NativeReceipt {
  id: string;
  agent: AgentKind;
  session_id: string;
  state: "confirmed" | "failed" | "uncertain";
  decided_at_ms: number;
}

export interface ApprovalHistoryEntry {
  id: string;
  session_id: string;
  agent: AgentKind;
  tool_name: string;
  summary: string;
  outcome: ApprovalOutcome;
  reason: string | null;
  risk_level: RiskLevel;
  decided_at_ms: number;
}

export interface AllowRuleView {
  scope: RuleScope;
  session_id: string | null;
  tool_name: string;
}
