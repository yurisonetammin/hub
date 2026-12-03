use super::*;

impl HudStateManager {
    #[allow(clippy::too_many_arguments)]
    pub fn handle_lifecycle_event(
        &self,
        agent: AgentKind,
        session_id: String,
        event_name: &str,
        cwd: Option<String>,
        pid: Option<u32>,
        title_hint: Option<String>,
        tool_name: Option<String>,
        summary: Option<String>,
        status_hint: Option<SessionStatus>,
        source: SessionSource,
    ) {
        self.handle_lifecycle_with_reply(
            agent,
            session_id,
            event_name,
            cwd,
            pid,
            title_hint,
            tool_name,
            summary,
            status_hint,
            source,
            None,
        );
    }

    pub(super) fn handle_lifecycle_with_reply(
        &self,
        agent: AgentKind,
        session_id: String,
        event_name: &str,
        cwd: Option<String>,
        pid: Option<u32>,
        title_hint: Option<String>,
        tool_name: Option<String>,
        summary: Option<String>,
        status_hint: Option<SessionStatus>,
        source: SessionSource,
        reply_preview: Option<String>,
    ) {
        let now = Utc::now().timestamp_millis();
        let inferred_status = status_hint.unwrap_or_else(|| infer_status_from_event(event_name));
        let activity = summary.unwrap_or_else(|| match tool_name.as_deref() {
            Some(tool) => format!("{event_name}: {tool}"),
            None => format!("事件: {event_name}"),
        });

        let mut pending_notify: Option<HudNotificationEvent> = None;
        {
            let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
            let has_pending = guard
                .approvals
                .values()
                .any(|a| a.request.session_id == session_id);
            let prev_status = guard.sessions.get(&session_id).map(|s| s.status);

            let entry = guard.sessions.entry(session_id.clone()).or_insert_with(|| {
                SessionView::new_base(
                    session_id.clone(),
                    agent,
                    derive_title(agent, title_hint.as_deref(), cwd.as_deref()),
                    cwd.clone(),
                    pid,
                    inferred_status,
                    activity.clone(),
                    source,
                    now,
                )
            });

            if let Some(new_cwd) = cwd {
                if !new_cwd.trim().is_empty() {
                    entry.cwd = Some(new_cwd);
                }
            }
            if let Some(new_pid) = pid {
                entry.pid = Some(new_pid);
            }
            if title_hint.is_some() || entry.cwd.is_some() {
                entry.title = derive_title(agent, title_hint.as_deref(), entry.cwd.as_deref());
            }
            entry.source = source;
            entry.updated_at_ms = now;
            entry.activity = activity.clone();
            entry.status = if has_pending {
                SessionStatus::WaitingApproval
            } else {
                inferred_status
            };

            let new_reply = if inferred_status == SessionStatus::Done && !has_pending {
                reply_preview
                    .as_deref()
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .and_then(|text| {
                        let text: String = text.chars().take(2_000).collect();
                        let repeated_stop = prev_status == Some(SessionStatus::Done)
                            && entry
                                .reply_preview
                                .as_ref()
                                .is_some_and(|previous| previous.text == text);
                        (!repeated_stop).then_some(text)
                    })
            } else {
                None
            };
            if let Some(text) = &new_reply {
                entry.reply_preview = Some(ReplyPreview {
                    id: Uuid::new_v4().to_string(),
                    text: text.clone(),
                    completed_at_ms: now,
                    dismissed: false,
                });
            }

            if !has_pending
                && matches!(
                    prev_status,
                    Some(
                        SessionStatus::Running
                            | SessionStatus::WaitingApproval
                            | SessionStatus::WaitingInput
                    )
                )
                || new_reply.is_some()
            {
                if entry.status == SessionStatus::Done && prev_status != Some(SessionStatus::Done) {
                    pending_notify = Some(HudNotificationEvent {
                        kind: NotifyKind::SessionDone,
                        agent,
                        title: format!("{} 任务完成", agent.label()),
                        body: format!(
                            "{} · {}",
                            entry.title,
                            new_reply
                                .as_deref()
                                .unwrap_or(&activity)
                                .chars()
                                .take(240)
                                .collect::<String>()
                        ),
                        high_risk: false,
                    });
                } else if entry.status == SessionStatus::Error {
                    pending_notify = Some(HudNotificationEvent {
                        kind: NotifyKind::SessionError,
                        agent,
                        title: format!("{} 执行异常", agent.label()),
                        body: format!("{} · {}", entry.title, activity),
                        high_risk: true,
                    });
                }
            }

            self.broadcast_locked(&mut guard);
        }

        if let Some(ev) = pending_notify {
            let (config, surface) = {
                let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
                let surface = guard
                    .sessions
                    .get(&session_id)
                    .and_then(|session| session.client_surface.clone());
                (guard.config.clone(), surface)
            };
            if crate::clients::allow_notify(&config, ev.agent, surface.as_deref()) {
                self.emit_notification(ev);
            }
        }
    }

    pub fn dismiss_reply_preview(&self, session_id: &str, reply_id: &str) -> bool {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let Some(preview) = guard
            .sessions
            .get_mut(session_id)
            .and_then(|session| session.reply_preview.as_mut())
            .filter(|preview| preview.id == reply_id && !preview.dismissed)
        else {
            return false;
        };
        preview.dismissed = true;
        self.broadcast_locked(&mut guard);
        true
    }

    pub fn codex_thread_ids(&self) -> Vec<String> {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let mut threads: Vec<_> = guard
            .sessions
            .values()
            .filter(|session| {
                session.agent == AgentKind::Codex && Uuid::parse_str(&session.id).is_ok()
            })
            .collect();
        threads.sort_unstable_by_key(|session| std::cmp::Reverse(session.updated_at_ms));
        threads
            .into_iter()
            .take(16)
            .map(|session| session.id.clone())
            .collect()
    }
}
