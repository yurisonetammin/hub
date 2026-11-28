use super::*;

impl HudStateManager {
    pub fn resolve_approval(&self, approval_id: &str, decision: ApprovalDecision) -> bool {
        self.resolve_approval_internal(approval_id, decision, false)
    }

    pub(super) fn resolve_approval_internal(
        &self,
        approval_id: &str,
        decision: ApprovalDecision,
        is_timeout: bool,
    ) -> bool {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let Some(pending) = guard.approvals.get(approval_id) else {
            return false;
        };
        if !pending.request.interaction.permits(&decision)
            || matches!(decision, ApprovalDecision::AlwaysAllowSession)
                && (pending.request.risk_level == RiskLevel::High
                    || pending.request.allows_session_rule == Some(false))
        {
            return false;
        }
        let Some(entry) = guard.approvals.remove(approval_id) else {
            return false;
        };

        let session_id = entry.request.session_id.clone();
        let tool_name = entry.request.tool_name.clone();
        let now = Utc::now().timestamp_millis();

        let delivered_to_owner = entry.responder.send(decision.clone()).is_ok();
        if entry.native && delivered_to_owner {
            let requires_reply = match &decision {
                ApprovalDecision::Fallback => false,
                ApprovalDecision::Answer { answers } => !answers.is_empty(),
                _ => true,
            };
            guard
                .native_choices
                .insert(approval_id.to_owned(), requires_reply);
        }
        if !entry.native
            && delivered_to_owner
            && matches!(decision, ApprovalDecision::AlwaysAllowSession)
        {
            guard
                .always_allow
                .insert((session_id.clone(), tool_name.clone()));
        }

        let still_pending = guard
            .approvals
            .values()
            .find(|a| a.request.session_id == session_id)
            .map(|a| match a.request.interaction {
                ApprovalInteraction::Question { .. } => SessionStatus::WaitingInput,
                _ => SessionStatus::WaitingApproval,
            });

        if let Some(session) = guard.sessions.get_mut(&session_id) {
            session.updated_at_ms = now;
            if let Some(status) = still_pending {
                session.status = status;
            } else if !delivered_to_owner || entry.native {
                session.status = SessionStatus::WaitingInput;
            } else {
                match &decision {
                    ApprovalDecision::AllowOnce => {
                        session.status = SessionStatus::Running;
                        session.activity = format!("已允许执行: {tool_name}");
                    }
                    ApprovalDecision::AlwaysAllowSession => {
                        session.status = SessionStatus::Running;
                        session.activity = format!("已设为本会话始终允许: {tool_name}");
                    }
                    ApprovalDecision::Deny { reason } => {
                        session.status = SessionStatus::WaitingInput;
                        session.activity = match reason {
                            Some(r) if !r.trim().is_empty() => format!("已拒绝 {tool_name}: {r}"),
                            _ => format!("已拒绝执行: {tool_name}"),
                        };
                    }
                    ApprovalDecision::Fallback => {
                        session.status = SessionStatus::WaitingInput;
                        session.activity = if is_timeout {
                            format!("审批超时，已回退原客户端: {tool_name}")
                        } else {
                            format!("已回退原客户端处理: {tool_name}")
                        };
                    }
                    ApprovalDecision::Answer { .. }
                    | ApprovalDecision::ApprovePlan { .. }
                    | ApprovalDecision::KeepPlanning { .. } => {
                        session.status = SessionStatus::Running;
                        session.activity = match decision {
                            ApprovalDecision::Answer { .. } => "已发送提问答复",
                            ApprovalDecision::ApprovePlan { .. } => "已批准计划",
                            _ => "已提交计划修改意见",
                        }
                        .to_string();
                    }
                }
            }
        }

        if entry.native
            || !delivered_to_owner
            || !matches!(entry.request.interaction, ApprovalInteraction::Tool)
        {
            self.broadcast_locked(&mut guard);
            return delivered_to_owner;
        }
        let (outcome, hist_reason) = match &decision {
            ApprovalDecision::AllowOnce => (ApprovalOutcome::AllowedOnce, None),
            ApprovalDecision::AlwaysAllowSession => (ApprovalOutcome::AlwaysAllowed, None),
            ApprovalDecision::Deny { reason } => (ApprovalOutcome::Denied, reason.clone()),
            ApprovalDecision::Fallback => (
                if is_timeout {
                    ApprovalOutcome::TimedOutFallback
                } else {
                    ApprovalOutcome::ManualFallback
                },
                None,
            ),
            _ => return false,
        };

        self.push_history_locked(
            &mut guard,
            ApprovalHistoryEntry {
                id: entry.request.id.clone(),
                session_id,
                agent: entry.request.agent,
                tool_name,
                summary: entry.request.summary,
                outcome,
                reason: hist_reason,
                risk_level: entry.request.risk_level,
                decided_at_ms: now,
            },
        );

        self.broadcast_locked(&mut guard);
        true
    }

    pub fn withdraw_native_approval(&self, approval_id: &str) {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        if !guard
            .approvals
            .get(approval_id)
            .is_some_and(|entry| entry.native)
        {
            return;
        }
        let Some(entry) = guard.approvals.remove(approval_id) else {
            return;
        };
        let _ = entry.responder.send(ApprovalDecision::Fallback);
        let session_id = entry.request.session_id;
        if !guard
            .approvals
            .values()
            .any(|other| other.request.session_id == session_id)
        {
            if let Some(session) = guard.sessions.get_mut(&session_id) {
                session.status = SessionStatus::WaitingInput;
            }
        }
        self.broadcast_locked(&mut guard);
    }

    pub fn take_native_choice(&self, approval_id: &str) -> Option<bool> {
        self.inner
            .lock()
            .expect("HudStateInner mutex poisoned")
            .native_choices
            .remove(approval_id)
    }

    pub fn record_native_receipt(&self, id: String, session_id: String, state: NativeReceiptState) {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let now = Utc::now().timestamp_millis();
        guard
            .native_receipts
            .retain(|receipt| receipt.id != id && now - receipt.decided_at_ms < 120_000);
        guard.native_receipts.push(NativeReceipt {
            id,
            agent: AgentKind::Codex,
            session_id: session_id.clone(),
            state,
            decided_at_ms: now,
        });
        if guard.native_receipts.len() > 12 {
            guard.native_receipts.remove(0);
        }
        if matches!(state, NativeReceiptState::Confirmed)
            && !guard
                .approvals
                .values()
                .any(|entry| entry.request.session_id == session_id)
        {
            if let Some(session) = guard
                .sessions
                .get_mut(&session_id)
                .filter(|session| session.status == SessionStatus::WaitingInput)
            {
                session.status = SessionStatus::Running;
                session.updated_at_ms = now;
            }
        }
        self.broadcast_locked(&mut guard);
    }
}
