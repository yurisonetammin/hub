use crate::agents::types::{SessionDelta, UsageDelta};
use crate::ledger::UsageLedger;
use crate::protocol::*;
use crate::safety::assess_risk;
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

const MAX_HISTORY_STORED: usize = 200;
const MAX_HISTORY_SNAPSHOT: usize = 50;

struct PendingApprovalEntry {
    request: ApprovalRequest,
    responder: oneshot::Sender<ApprovalDecision>,
}

struct HudStateInner {
    sessions: HashMap<String, SessionView>,
    approvals: HashMap<String, PendingApprovalEntry>,
    always_allow: HashSet<(String, String)>,
    history: Vec<ApprovalHistoryEntry>,
    ledger: UsageLedger,
    accounts: Vec<AccountQuotaView>,
    config: HudConfig,
    http_bridge_url: Option<String>,
    http_bridge_token: Option<String>,
    rail_collapsed: bool,
    hotkeys: Vec<HotkeyBindingStatus>,
}

#[derive(Clone)]
pub struct HudStateManager {
    inner: Arc<Mutex<HudStateInner>>,
    notify_tx: broadcast::Sender<HudSnapshot>,
    notify_event_tx: broadcast::Sender<HudNotificationEvent>,
    hook_exe_path: Option<String>,
    pipe_name: String,
    config_path: Option<PathBuf>,
    history_path: Option<PathBuf>,
}

impl HudStateManager {
    pub fn new(
        config_path: Option<PathBuf>,
        hook_exe_path: Option<String>,
        pipe_name: impl Into<String>,
    ) -> Self {
        let config = config_path
            .as_deref()
            .and_then(load_config_from_path)
            .unwrap_or_default();
        let base_dir = config_path.as_deref().and_then(|p| p.parent());
        let history_path = base_dir.map(|dir| dir.join("history.json"));
        let ledger_path = base_dir.map(|dir| dir.join("ledger.jsonl"));
        let history = history_path
            .as_deref()
            .and_then(load_history_from_path)
            .unwrap_or_default();
        let ledger = UsageLedger::load(ledger_path);

        let (notify_tx, _) = broadcast::channel(64);
        let (notify_event_tx, _) = broadcast::channel(64);
        Self {
            inner: Arc::new(Mutex::new(HudStateInner {
                sessions: HashMap::new(),
                approvals: HashMap::new(),
                always_allow: HashSet::new(),
                history,
                ledger,
                accounts: Vec::new(),
                config,
                http_bridge_url: None,
                http_bridge_token: None,
                rail_collapsed: false,
                hotkeys: Vec::new(),
            })),
            notify_tx,
            notify_event_tx,
            hook_exe_path,
            pipe_name: pipe_name.into(),
            config_path,
            history_path,
        }
    }

    pub fn set_http_bridge_info(&self, url: Option<String>, token: Option<String>) {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.http_bridge_url = url;
        guard.http_bridge_token = token;
        self.broadcast_locked(&guard);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<HudSnapshot> {
        self.notify_tx.subscribe()
    }

    pub fn subscribe_notifications(&self) -> broadcast::Receiver<HudNotificationEvent> {
        self.notify_event_tx.subscribe()
    }

    pub fn pipe_name(&self) -> &str {
        &self.pipe_name
    }

    pub fn snapshot(&self) -> HudSnapshot {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        self.build_snapshot_locked(&guard)
    }

    fn build_snapshot_locked(&self, guard: &HudStateInner) -> HudSnapshot {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut approvals: Vec<ApprovalRequest> = guard
            .approvals
            .values()
            .map(|entry| {
                *counts.entry(entry.request.session_id.as_str()).or_insert(0) += 1;
                entry.request.clone()
            })
            .collect();
        approvals.sort_by_key(|a| a.created_at_ms);

        let mut child_counts: HashMap<&str, usize> = HashMap::new();
        for s in guard.sessions.values() {
            if let Some(ref parent) = s.parent_session_id {
                *child_counts.entry(parent.as_str()).or_insert(0) += 1;
            }
        }
        let mut sessions: Vec<SessionView> = guard
            .sessions
            .values()
            .cloned()
            .map(|mut s| {
                s.pending_approval_count = *counts.get(s.id.as_str()).unwrap_or(&0);
                if let Some(&c) = child_counts.get(s.id.as_str()) {
                    s.subagent_count = s.subagent_count.max(c);
                }
                if s.pending_approval_count > 0 {
                    s.status = SessionStatus::WaitingApproval;
                }
                s
            })
            .collect();

        sessions.sort_by(|a, b| {
            a.status
                .priority_rank()
                .cmp(&b.status.priority_rank())
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
        });

        let mut rules: Vec<AllowRuleView> = guard
            .config
            .global_allow_tools
            .iter()
            .map(|tool| AllowRuleView {
                scope: RuleScope::Global,
                session_id: None,
                tool_name: tool.clone(),
            })
            .collect();

        let mut session_rules: Vec<AllowRuleView> = guard
            .always_allow
            .iter()
            .map(|(sid, tool)| AllowRuleView {
                scope: RuleScope::Session,
                session_id: Some(sid.clone()),
                tool_name: tool.clone(),
            })
            .collect();
        session_rules.sort_by(|a, b| {
            a.session_id
                .cmp(&b.session_id)
                .then_with(|| a.tool_name.cmp(&b.tool_name))
        });
        rules.extend(session_rules);

        let history: Vec<ApprovalHistoryEntry> = guard
            .history
            .iter()
            .rev()
            .take(MAX_HISTORY_SNAPSHOT)
            .cloned()
            .collect();

        let usage = guard.ledger.summarize(guard.config.daily_budget_usd);

        HudSnapshot {
            sessions,
            approvals,
            config: guard.config.clone(),
            hook_exe_path: self.hook_exe_path.clone(),
            pipe_name: self.pipe_name.clone(),
            history,
            rules,
            usage,
            accounts: guard.accounts.clone(),
            http_bridge_url: guard.http_bridge_url.clone(),
            http_bridge_token: guard.http_bridge_token.clone(),
            rail_collapsed: guard.rail_collapsed,
            hotkeys: guard.hotkeys.clone(),
        }
    }

    fn broadcast_locked(&self, guard: &HudStateInner) {
        let snap = self.build_snapshot_locked(guard);
        let _ = self.notify_tx.send(snap);
    }

    fn push_history_locked(&self, guard: &mut HudStateInner, entry: ApprovalHistoryEntry) {
        guard.history.push(entry);
        if guard.history.len() > MAX_HISTORY_STORED {
            let overflow = guard.history.len() - MAX_HISTORY_STORED;
            guard.history.drain(0..overflow);
        }
        if let Some(path) = self.history_path.as_deref() {
            let _ = save_history_to_path(path, &guard.history);
        }
    }

    fn emit_notification(&self, ev: HudNotificationEvent) {
        let _ = self.notify_event_tx.send(ev);
    }

    pub fn config(&self) -> HudConfig {
        self.inner
            .lock()
            .expect("HudStateInner mutex poisoned")
            .config
            .clone()
    }

    pub fn update_config<F>(&self, f: F) -> HudConfig
    where
        F: FnOnce(&mut HudConfig),
    {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        f(&mut guard.config);
        guard.config.rail_y_ratio = guard.config.rail_y_ratio.clamp(0.05, 0.92);
        guard.config.daily_budget_usd = guard.config.daily_budget_usd.clamp(0.5, 10_000.0);
        guard.config.surface_opacity = guard.config.surface_opacity.clamp(0.65, 0.98);
        guard.config.glow_warn_pct = guard.config.glow_warn_pct.clamp(20, 90);
        let min_danger = (guard.config.glow_warn_pct + 5).min(100);
        guard.config.glow_danger_pct = guard.config.glow_danger_pct.clamp(min_danger, 100);
        let updated = guard.config.clone();
        if let Some(path) = self.config_path.as_deref() {
            let _ = save_config_to_path(path, &updated);
        }
        self.broadcast_locked(&guard);
        updated
    }

    pub fn set_rail_collapsed(&self, collapsed: bool) -> bool {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        if guard.rail_collapsed == collapsed {
            return false;
        }
        guard.rail_collapsed = collapsed;
        self.broadcast_locked(&guard);
        true
    }

    pub fn is_rail_collapsed(&self) -> bool {
        self.inner
            .lock()
            .expect("HudStateInner mutex poisoned")
            .rail_collapsed
    }

    pub fn set_hotkey_statuses(&self, statuses: Vec<HotkeyBindingStatus>) {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.hotkeys = statuses;
        self.broadcast_locked(&guard);
    }

    pub fn set_account_quotas(&self, accounts: Vec<AccountQuotaView>) {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.accounts = accounts;
        self.broadcast_locked(&guard);
    }

    pub fn record_usage_delta(&self, delta: UsageDelta) -> bool {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let inserted = guard.ledger.record_delta(delta);
        if inserted {
            self.broadcast_locked(&guard);
        }
        inserted
    }

    pub fn resolve_top_approval_via_hotkey(&self, approve: bool) -> Result<String, String> {
        let target = {
            let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
            guard
                .approvals
                .values()
                .min_by_key(|e| e.request.created_at_ms)
                .map(|e| e.request.clone())
        };

        let Some(req) = target else {
            return Err("当前没有待审批请求".to_string());
        };

        if approve && req.risk_level == RiskLevel::High {
            return Err("高危操作禁止快捷键直接放行，请在面板人工确认".to_string());
        }

        let decision = if approve {
            ApprovalDecision::AllowOnce
        } else {
            ApprovalDecision::Deny {
                reason: Some("全局快捷键快速拒绝".to_string()),
            }
        };

        if self.resolve_approval(&req.id, decision) {
            Ok(format!("[{}] {}", req.tool_name, req.summary))
        } else {
            Err("审批已被处理".to_string())
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_usage(
        &self,
        event_key: String,
        timestamp_ms: i64,
        agent: AgentKind,
        session_id: String,
        project: String,
        model: String,
        input_tokens: u64,
        output_tokens: u64,
        cache_read_tokens: u64,
        cache_write_tokens: u64,
    ) -> bool {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let inserted = guard.ledger.record(
            event_key,
            timestamp_ms,
            agent,
            session_id,
            project,
            model,
            input_tokens,
            output_tokens,
            cache_read_tokens,
            cache_write_tokens,
        );
        if inserted {
            self.broadcast_locked(&guard);
        }
        inserted
    }

    pub fn clear_ledger(&self) -> HudSnapshot {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.ledger.clear();
        self.broadcast_locked(&guard);
        self.build_snapshot_locked(&guard)
    }

    pub fn export_ledger_csv(&self) -> String {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.ledger.export_csv()
    }

    pub fn revoke_session_rule(&self, session_id: &str, tool_name: &str) -> HudSnapshot {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard
            .always_allow
            .remove(&(session_id.to_string(), tool_name.to_string()));
        self.broadcast_locked(&guard);
        self.build_snapshot_locked(&guard)
    }

    pub fn add_global_allow_tool(&self, tool_name: &str) -> HudSnapshot {
        let trimmed = tool_name.trim();
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        if !trimmed.is_empty()
            && !guard
                .config
                .global_allow_tools
                .iter()
                .any(|t| t.eq_ignore_ascii_case(trimmed))
        {
            guard.config.global_allow_tools.push(trimmed.to_string());
            if let Some(path) = self.config_path.as_deref() {
                let _ = save_config_to_path(path, &guard.config);
            }
            self.broadcast_locked(&guard);
        }
        self.build_snapshot_locked(&guard)
    }

    pub fn remove_global_allow_tool(&self, tool_name: &str) -> HudSnapshot {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let before = guard.config.global_allow_tools.len();
        guard
            .config
            .global_allow_tools
            .retain(|t| !t.eq_ignore_ascii_case(tool_name.trim()));
        if guard.config.global_allow_tools.len() != before {
            if let Some(path) = self.config_path.as_deref() {
                let _ = save_config_to_path(path, &guard.config);
            }
            self.broadcast_locked(&guard);
        }
        self.build_snapshot_locked(&guard)
    }

    pub fn clear_history(&self) -> HudSnapshot {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.history.clear();
        if let Some(path) = self.history_path.as_deref() {
            let _ = save_history_to_path(path, &guard.history);
        }
        self.broadcast_locked(&guard);
        self.build_snapshot_locked(&guard)
    }

    pub fn handle_ipc_request(&self, req: IpcRequest) -> IpcAction {
        match req {
            IpcRequest::Ping => IpcAction::Immediate(IpcResponse::Pong {
                version: env!("CARGO_PKG_VERSION").to_string(),
            }),
            IpcRequest::LifecycleEvent {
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
            } => {
                self.handle_lifecycle_event(
                    agent,
                    session_id,
                    &event_name,
                    cwd,
                    pid,
                    title_hint,
                    tool_name,
                    summary,
                    status_hint,
                    source.unwrap_or(SessionSource::Hook),
                );
                IpcAction::Immediate(IpcResponse::Ack)
            }
            IpcRequest::RequestApproval {
                agent,
                session_id,
                cwd,
                pid,
                title_hint,
                tool_name,
                summary,
                raw_args,
                timeout_secs,
            } => {
                let rx = self.submit_approval(
                    agent,
                    session_id,
                    cwd,
                    pid,
                    title_hint,
                    tool_name,
                    summary,
                    raw_args,
                    timeout_secs,
                    SessionSource::Hook,
                );
                IpcAction::AwaitApproval(rx)
            }
        }
    }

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

            let entry = guard
                .sessions
                .entry(session_id.clone())
                .or_insert_with(|| {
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

            if !has_pending
                && matches!(
                    prev_status,
                    Some(SessionStatus::Running | SessionStatus::WaitingApproval)
                )
            {
                if entry.status == SessionStatus::Done {
                    pending_notify = Some(HudNotificationEvent {
                        kind: NotifyKind::SessionDone,
                        agent,
                        title: format!("{} 任务完成", agent.label()),
                        body: format!("{} · {}", entry.title, activity),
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

            self.broadcast_locked(&guard);
        }

        if let Some(ev) = pending_notify {
            self.emit_notification(ev);
        }
    }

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
        let now = Utc::now().timestamp_millis();
        let (tx, rx) = oneshot::channel();
        let (risk_level, risk_reason) = assess_risk(&tool_name, &summary, &raw_args);

        let notify_ev: HudNotificationEvent;
        let spawn_timeout: (String, u64);

        {
            let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
            let effective_timeout = timeout_secs
                .unwrap_or(guard.config.approval_timeout_secs)
                .clamp(5, 300);

            let can_auto_approve = risk_level == RiskLevel::Normal
                && (guard
                    .always_allow
                    .contains(&(session_id.clone(), tool_name.clone()))
                    || guard
                        .config
                        .global_allow_tools
                        .iter()
                        .any(|t| t.eq_ignore_ascii_case(&tool_name))
                    || guard.config.auto_approve_safe);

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
            } else if guard.config.auto_approve_safe {
                Some("安全模式自动放行普通操作")
            } else {
                None
            };

            let session_entry = guard
                .sessions
                .entry(session_id.clone())
                .or_insert_with(|| {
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
                self.broadcast_locked(&guard);
                return rx;
            }

            let approval_id = Uuid::new_v4().to_string();
            let expires_at_ms = now + (effective_timeout as i64) * 1000;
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
            };

            session_entry.status = SessionStatus::WaitingApproval;
            session_entry.activity = if risk_level == RiskLevel::High {
                format!("高危待审 {tool_name}: {summary}")
            } else {
                format!("等待审批 {tool_name}: {summary}")
            };

            let title_prefix = if risk_level == RiskLevel::High {
                format!("{} 高危操作待审", agent.label())
            } else {
                format!("{} 请求权限审批", agent.label())
            };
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
                },
            );
            self.broadcast_locked(&guard);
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

    pub fn resolve_approval(&self, approval_id: &str, decision: ApprovalDecision) -> bool {
        self.resolve_approval_internal(approval_id, decision, false)
    }

    fn resolve_approval_internal(
        &self,
        approval_id: &str,
        decision: ApprovalDecision,
        is_timeout: bool,
    ) -> bool {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let Some(entry) = guard.approvals.remove(approval_id) else {
            return false;
        };

        let session_id = entry.request.session_id.clone();
        let tool_name = entry.request.tool_name.clone();
        let now = Utc::now().timestamp_millis();

        if matches!(decision, ApprovalDecision::AlwaysAllowSession) {
            guard
                .always_allow
                .insert((session_id.clone(), tool_name.clone()));
        }

        let still_pending = guard
            .approvals
            .values()
            .any(|a| a.request.session_id == session_id);

        if let Some(session) = guard.sessions.get_mut(&session_id) {
            session.updated_at_ms = now;
            if still_pending {
                session.status = SessionStatus::WaitingApproval;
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
                }
            }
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

        let _ = entry.responder.send(decision);
        self.broadcast_locked(&guard);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_watcher_session(
        &self,
        agent: AgentKind,
        session_id: String,
        cwd: Option<String>,
        pid: Option<u32>,
        title_hint: Option<String>,
        status: SessionStatus,
        activity: String,
        source: SessionSource,
        updated_at_ms: i64,
    ) {
        let mut delta = SessionDelta::new(agent, session_id, status, activity, updated_at_ms);
        delta.cwd = cwd;
        delta.pid = pid;
        delta.title_hint = title_hint;
        delta.source = source;
        self.apply_session_delta(delta);
    }

    pub fn apply_session_delta(&self, delta: SessionDelta) {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let has_pending = guard.approvals.values().any(|a| a.request.session_id == delta.session_id);
        let changed = if let Some(existing) = guard.sessions.get_mut(&delta.session_id) {
            if existing.source == SessionSource::Hook
                && delta.source != SessionSource::Hook
                && (delta.updated_at_ms - existing.updated_at_ms) < 5_000
            {
                return;
            }
            delta.merge_into_existing(existing, has_pending, derive_title)
        } else {
            let title = derive_title(delta.agent, delta.title_hint.as_deref(), delta.cwd.as_deref());
            let sid = delta.session_id.clone();
            guard.sessions.insert(sid, delta.into_session_view(title, has_pending));
            true
        };
        if changed {
            self.broadcast_locked(&guard);
        }
    }

    pub fn prune_and_age_sessions(&self) {
        let now = Utc::now().timestamp_millis();
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let mut changed = false;

        let pending_sessions: HashSet<String> = guard
            .approvals
            .values()
            .map(|a| a.request.session_id.clone())
            .collect();

        for session in guard.sessions.values_mut() {
            if pending_sessions.contains(&session.id) {
                continue;
            }
            let age_ms = now - session.updated_at_ms;
            if session.status == SessionStatus::Running && age_ms > 90_000 {
                session.status = SessionStatus::Idle;
                session.activity = "会话暂无新输出".to_string();
                changed = true;
            }
        }

        let before = guard.sessions.len();
        guard.sessions.retain(|id, s| {
            if pending_sessions.contains(id) {
                return true;
            }
            let age_ms = now - s.updated_at_ms;
            !(matches!(s.status, SessionStatus::Idle | SessionStatus::Done) && age_ms > 7_200_000)
        });
        if guard.sessions.len() != before {
            changed = true;
        }

        if changed {
            self.broadcast_locked(&guard);
        }
    }

    pub fn get_session(&self, session_id: &str) -> Option<SessionView> {
        self.inner
            .lock()
            .expect("HudStateInner mutex poisoned")
            .sessions
            .get(session_id)
            .cloned()
    }
}

pub enum IpcAction {
    Immediate(IpcResponse),
    AwaitApproval(oneshot::Receiver<ApprovalDecision>),
}

fn infer_status_from_event(event_name: &str) -> SessionStatus {
    match event_name {
        "Stop" | "SessionEnd" | "stop" => SessionStatus::Done,
        "Notification" => SessionStatus::WaitingInput,
        "PermissionRequest" => SessionStatus::WaitingApproval,
        _ => SessionStatus::Running,
    }
}

pub fn derive_title(agent: AgentKind, title_hint: Option<&str>, cwd: Option<&str>) -> String {
    if let Some(hint) = title_hint {
        let trimmed = hint.trim();
        if !trimmed.is_empty() {
            return trimmed.chars().take(42).collect();
        }
    }
    if let Some(dir) = cwd {
        let clean = dir.trim_end_matches(['\\', '/']);
        if let Some(base) = Path::new(clean).file_name().and_then(|s| s.to_str()) {
            if !base.is_empty() {
                return base.to_string();
            }
        }
    }
    format!("{} 会话", agent.label())
}

fn load_config_from_path(path: &Path) -> Option<HudConfig> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_config_to_path(path: &Path, config: &HudConfig) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(config)?;
    std::fs::write(path, json)
}

fn load_history_from_path(path: &Path) -> Option<Vec<ApprovalHistoryEntry>> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_history_to_path(path: &Path, history: &[ApprovalHistoryEntry]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(history)?;
    std::fs::write(path, json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn approval_queue_and_session_always_allow() {
        let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
        let rx1 = mgr.submit_approval(
            AgentKind::Codex,
            "sess-1".into(),
            Some(r"E:\repo\demo".into()),
            Some(1234),
            None,
            "Bash".into(),
            "cargo test".into(),
            serde_json::json!({"command": "cargo test"}),
            Some(30),
            SessionSource::Hook,
        );

        let snap1 = mgr.snapshot();
        assert_eq!(snap1.approvals.len(), 1);
        assert_eq!(snap1.sessions[0].status, SessionStatus::WaitingApproval);
        assert_eq!(snap1.sessions[0].title, "demo");

        let approval_id = snap1.approvals[0].id.clone();
        assert!(mgr.resolve_approval(&approval_id, ApprovalDecision::AlwaysAllowSession));
        assert_eq!(rx1.await.unwrap(), ApprovalDecision::AlwaysAllowSession);

        let snap2 = mgr.snapshot();
        assert!(snap2.approvals.is_empty());
        assert_eq!(snap2.sessions[0].status, SessionStatus::Running);
        assert_eq!(snap2.rules.len(), 1);

        let rx2 = mgr.submit_approval(
            AgentKind::Codex,
            "sess-1".into(),
            None,
            None,
            None,
            "Bash".into(),
            "cargo clippy".into(),
            serde_json::json!({"command": "cargo clippy"}),
            Some(30),
            SessionSource::Hook,
        );
        assert_eq!(rx2.await.unwrap(), ApprovalDecision::AllowOnce);
        assert!(mgr.snapshot().approvals.is_empty());
        assert_eq!(mgr.snapshot().history.len(), 2);
    }

    #[tokio::test]
    async fn high_risk_bypasses_auto_approve_and_session_allowlist() {
        let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
        mgr.update_config(|c| c.auto_approve_safe = true);

        let rx1 = mgr.submit_approval(
            AgentKind::Codex,
            "sess-hr".into(),
            None,
            None,
            None,
            "Bash".into(),
            "cargo test".into(),
            serde_json::json!({"command": "cargo test"}),
            Some(30),
            SessionSource::Hook,
        );
        assert_eq!(rx1.await.unwrap(), ApprovalDecision::AllowOnce);
        assert!(mgr.snapshot().approvals.is_empty());

        let _rx_hr = mgr.submit_approval(
            AgentKind::Codex,
            "sess-hr".into(),
            None,
            None,
            None,
            "Bash".into(),
            "git push --force origin main".into(),
            serde_json::json!({"command": "git push --force origin main"}),
            Some(30),
            SessionSource::Hook,
        );
        let snap = mgr.snapshot();
        assert_eq!(snap.approvals.len(), 1);
        assert_eq!(snap.approvals[0].risk_level, RiskLevel::High);
        assert!(snap.approvals[0].risk_reason.is_some());
    }

    #[tokio::test]
    async fn global_allow_and_history_persistence() {
        let dir = TempDir::new().unwrap();
        let cfg_path = dir.path().join("config.json");
        let mgr = HudStateManager::new(Some(cfg_path.clone()), None, DEFAULT_PIPE_NAME);

        let snap = mgr.add_global_allow_tool("read_file");
        assert_eq!(snap.rules.len(), 1);
        assert_eq!(snap.rules[0].scope, RuleScope::Global);

        let rx = mgr.submit_approval(
            AgentKind::Antigravity,
            "agy-g".into(),
            None,
            None,
            None,
            "read_file".into(),
            "read Cargo.toml".into(),
            serde_json::json!({}),
            Some(30),
            SessionSource::Hook,
        );
        assert_eq!(rx.await.unwrap(), ApprovalDecision::AllowOnce);

        let mgr2 = HudStateManager::new(Some(cfg_path), None, DEFAULT_PIPE_NAME);
        let snap2 = mgr2.snapshot();
        assert_eq!(snap2.config.global_allow_tools, vec!["read_file"]);
        assert_eq!(snap2.history.len(), 1);
        assert_eq!(snap2.history[0].outcome, ApprovalOutcome::AutoAllowedRule);

        let snap3 = mgr2.remove_global_allow_tool("read_file");
        assert!(snap3.rules.is_empty());
    }

    #[tokio::test]
    async fn approval_timeout_resolves_with_fallback() {
        let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
        let rx = mgr.submit_approval(
            AgentKind::Antigravity,
            "agy-1".into(),
            Some(r"E:\agentgongztai\Agent HUD".into()),
            None,
            None,
            "run_command".into(),
            "npm run build".into(),
            serde_json::json!({"CommandLine": "npm run build"}),
            Some(10),
            SessionSource::Hook,
        );
        let id = mgr.snapshot().approvals[0].id.clone();
        assert!(mgr.resolve_approval(&id, ApprovalDecision::Fallback));
        assert_eq!(rx.await.unwrap(), ApprovalDecision::Fallback);
        let snap = mgr.snapshot();
        assert_eq!(snap.sessions[0].status, SessionStatus::WaitingInput);
        assert_eq!(snap.history[0].outcome, ApprovalOutcome::ManualFallback);
    }

    #[test]
    fn lifecycle_event_respects_pending_approval() {
        let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
        let _rx = mgr.submit_approval(
            AgentKind::WorkBuddy,
            "wb-1".into(),
            Some(r"C:\Users\Test\WorkBuddy\task1".into()),
            None,
            None,
            "Edit".into(),
            "edit main.rs".into(),
            serde_json::json!({}),
            Some(60),
            SessionSource::Hook,
        );
        mgr.handle_lifecycle_event(
            AgentKind::WorkBuddy,
            "wb-1".into(),
            "PostInvocation",
            None,
            None,
            None,
            None,
            Some("heartbeat".into()),
            Some(SessionStatus::Running),
            SessionSource::Hook,
        );
        let snap = mgr.snapshot();
        assert_eq!(snap.sessions[0].status, SessionStatus::WaitingApproval);
    }

    #[tokio::test]
    async fn threshold_clamping_and_hotkey_high_risk_guard() {
        let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
        let cfg = mgr.update_config(|c| {
            c.surface_opacity = 0.2;
            c.glow_warn_pct = 85;
            c.glow_danger_pct = 50;
        });
        assert!((cfg.surface_opacity - 0.65).abs() < f64::EPSILON);
        assert_eq!(cfg.glow_warn_pct, 85);
        assert_eq!(cfg.glow_danger_pct, 90);

        let _rx_hr = mgr.submit_approval(
            AgentKind::Codex,
            "hk-1".into(),
            None,
            None,
            None,
            "Bash".into(),
            "rm -rf ./dist".into(),
            serde_json::json!({"command": "rm -rf ./dist"}),
            Some(30),
            SessionSource::Hook,
        );
        let res = mgr.resolve_top_approval_via_hotkey(true);
        assert!(res.is_err());
        assert_eq!(mgr.snapshot().approvals.len(), 1);

        let deny_res = mgr.resolve_top_approval_via_hotkey(false);
        assert!(deny_res.is_ok());
        assert!(mgr.snapshot().approvals.is_empty());
    }
}
