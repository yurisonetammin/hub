use super::*;

impl HudStateManager {
    #[allow(clippy::too_many_arguments)]
    pub fn submit_approval(
        &self,
        agent: AgentKind,
        session_id: String,
        cwd: Option<String>,
        pid: Option<u32>,
        title_hint: Option<String>,
        tool_name: String,
        summary: String,
        raw_args: serde_json::Value,
        timeout_secs: Option<u64>,
        source: SessionSource,
    ) -> oneshot::Receiver<ApprovalDecision> {
        let Some(interaction) = ApprovalInteraction::for_hook(agent, &tool_name, &raw_args) else {
            let (tx, rx) = oneshot::channel();
            let _ = tx.send(ApprovalDecision::Fallback);
            return rx;
        };
        let summary = match &interaction {
            ApprovalInteraction::Question { questions } => {
                questions[0].question.chars().take(240).collect()
            }
            ApprovalInteraction::Plan { plan } => plan
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("Plan")
                .trim_start_matches(['#', ' '])
                .chars()
                .take(240)
                .collect(),
            ApprovalInteraction::Tool => summary,
        };
        self.submit_request(
            Uuid::new_v4().to_string(),
            agent,
            session_id,
            cwd,
            pid,
            title_hint,
            tool_name,
            summary,
            raw_args,
            timeout_secs,
            source,
            interaction,
            None,
        )
    }

    pub fn submit_native_approval(
        &self,
        id: String,
        session_id: String,
        cwd: Option<String>,
        pid: Option<u32>,
        tool_name: String,
        summary: String,
        raw_args: serde_json::Value,
        interaction: ApprovalInteraction,
        allows_session_rule: bool,
    ) -> oneshot::Receiver<ApprovalDecision> {
        self.submit_request(
            id,
            AgentKind::Codex,
            session_id,
            cwd,
            pid,
            Some("Codex Desktop".into()),
            tool_name,
            summary,
            raw_args,
            None,
            SessionSource::Hook,
            interaction,
            Some(allows_session_rule),
        )
    }

    fn submit_request(
        &self,
        approval_id: String,
        agent: AgentKind,
        session_id: String,
        cwd: Option<String>,
        pid: Option<u32>,
        title_hint: Option<String>,
        tool_name: String,
        summary: String,
        raw_args: serde_json::Value,
        timeout_secs: Option<u64>,
        source: SessionSource,
        interaction: ApprovalInteraction,
        allows_session_rule: Option<bool>,
    ) -> oneshot::Receiver<ApprovalDecision> {
        let now = Utc::now().timestamp_millis();
        let (tx, rx) = oneshot::channel();
        let native = allows_session_rule.is_some();
        let (risk_level, risk_reason) = assess_risk(&tool_name, &summary, &raw_args);

        let notify_ev: HudNotificationEvent;
        let spawn_timeout: (String, u64);

        {
            let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
            let requested_timeout = timeout_secs.unwrap_or(guard.config.approval_timeout_secs);
            let effective_timeout = if native {
                requested_timeout.clamp(5, 3_600)
            } else {
                crate::clients::effective_timeout(requested_timeout)
            };
            let prior_surface = guard
                .sessions
                .get(&session_id)
                .and_then(|session| session.client_surface.clone());
            let owner_surface = if native { Some("Desktop".into()) } else { prior_surface };
            let owner = crate::clients::client_id(agent, owner_surface.as_deref());
            let client_auto = crate::clients::client_safe_auto(&guard.config, owner);
            let accepted = crate::clients::accepts_interaction(&guard.config, owner, &interaction);

            let can_auto_approve = matches!(interaction, ApprovalInteraction::Tool)
                && !native
                && risk_level == RiskLevel::Normal
                && (guard
                    .always_allow
                    .contains(&(session_id.clone(), tool_name.clone()))
                    || guard
                        .config
                        .global_allow_tools
                        .iter()
                        .any(|t| t.eq_ignore_ascii_case(&tool_name))
                    || client_auto);

            let auto_reason = if guard
                .always_allow
                .contains(&(session_id.clone(), tool_name.clone()))
            {
                Some("会话白名单自动放行")
            } else if guard
                .config
                .global_allow_tools
                .iter()
                .any(|t| t.eq_ignore_ascii_case(&tool_name))
            {
                Some("全局工具白名单自动放行")
            } else if client_auto {
                Some("安全模式自动放行普通操作")
            } else {
                None
            };

            let session_entry = guard.sessions.entry(session_id.clone()).or_insert_with(|| {
                SessionView::new_base(
                    session_id.clone(),
                    agent,
                    derive_title(agent, title_hint.as_deref(), cwd.as_deref()),
                    cwd.clone(),
                    pid,
                    SessionStatus::Running,
                    String::new(),
                    source,
                    now,
                )
            });

            if let Some(new_cwd) = cwd.clone() {
                if !new_cwd.trim().is_empty() {
                    session_entry.cwd = Some(new_cwd);
                }
            }
            if let Some(new_pid) = pid {
                session_entry.pid = Some(new_pid);
            }
            session_entry.title =
                derive_title(agent, title_hint.as_deref(), session_entry.cwd.as_deref());
            session_entry.source = source;
            session_entry.updated_at_ms = now;
            if native {
                session_entry.client_surface = Some("Desktop".into());
            }
            if !accepted {
                let _ = tx.send(ApprovalDecision::Fallback);
                self.broadcast_locked(&mut guard);
                return rx;
            }

            if can_auto_approve {
                let reason_text = auto_reason.unwrap_or("规则自动放行").to_string();
                session_entry.status = SessionStatus::Running;
                session_entry.activity = format!("{reason_text}: {tool_name}");
                let _ = tx.send(ApprovalDecision::AllowOnce);

                self.push_history_locked(
                    &mut guard,
                    ApprovalHistoryEntry {
                        id: Uuid::new_v4().to_string(),
                        session_id,
                        agent,
                        tool_name,
                        summary,
                        outcome: ApprovalOutcome::AutoAllowedRule,
                        reason: Some(reason_text),
                        risk_level,
                        decided_at_ms: now,
                    },
                );
                self.broadcast_locked(&mut guard);
                return rx;
            }

            let expires_at_ms = now + (effective_timeout as i64) * 1000;
            let status = if matches!(interaction, ApprovalInteraction::Question { .. }) {
                SessionStatus::WaitingInput
            } else {
                SessionStatus::WaitingApproval
            };
            let title_prefix = match &interaction {
                ApprovalInteraction::Question { .. } => format!("{} 请求回答", agent.label()),
                ApprovalInteraction::Plan { .. } => format!("{} 请求审批计划", agent.label()),
                ApprovalInteraction::Tool if risk_level == RiskLevel::High => {
                    format!("{} 高危操作待审", agent.label())
                }
                ApprovalInteraction::Tool => format!("{} 请求权限审批", agent.label()),
            };
            let request = ApprovalRequest {
                id: approval_id.clone(),
                session_id: session_id.clone(),
                agent,
                cwd: session_entry.cwd.clone(),
                tool_name: tool_name.clone(),
                summary: summary.clone(),
                raw_args,
                risk_level,
                risk_reason: risk_reason.clone(),
                created_at_ms: now,
                expires_at_ms,
                interaction,
                allows_session_rule,
            };

            session_entry.status = status;
            session_entry.activity = format!("{title_prefix} · {summary}");
            notify_ev = HudNotificationEvent {
                kind: NotifyKind::ApprovalRequested,
                agent,
                title: title_prefix,
                body: format!("[{tool_name}] {summary}"),
                high_risk: risk_level == RiskLevel::High,
            };

            guard.approvals.insert(
                approval_id.clone(),
                PendingApprovalEntry {
                    request,
                    responder: tx,
                    native,
                    owner,
                },
            );
            self.broadcast_locked(&mut guard);
            spawn_timeout = (approval_id, effective_timeout);
        }

        self.emit_notification(notify_ev);

        let (approval_id, effective_timeout) = spawn_timeout;
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let mgr = self.clone();
            handle.spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(effective_timeout)).await;
                mgr.resolve_approval_internal(&approval_id, ApprovalDecision::Fallback, true);
            });
        }

        rx
    }
}
