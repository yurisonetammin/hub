use crate::account_monitor::AccountMonitor;
use crate::agents::eco::plans_relays::{project_manual_relays, ManualRelay, RelayReadings};
use crate::agents::types::SessionDelta;
use crate::ledger::UsageLedger;
use crate::protocol::*;
use crate::safety::assess_risk;
use chrono::Utc;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

mod accounts;
mod approval_resolution;
mod screens;
mod approval_submission;
mod ledger_queries;
mod lifecycle;
mod client_gate;
#[cfg(test)]
mod interaction_tests;

const MAX_HISTORY_STORED: usize = 200;
const MAX_HISTORY_SNAPSHOT: usize = 50;

struct PendingApprovalEntry {
    request: ApprovalRequest,
    responder: oneshot::Sender<ApprovalDecision>,
    native: bool,
    owner: &'static str,
}

struct HudStateInner {
    sessions: HashMap<String, SessionView>,
    approvals: HashMap<String, PendingApprovalEntry>,
    native_receipts: Vec<NativeReceipt>,
    native_choices: HashMap<String, bool>,
    always_allow: HashSet<(String, String)>,
    history: Vec<ApprovalHistoryEntry>,
    ledger: UsageLedger,
    accounts: Vec<AccountQuotaView>,
    account_monitor: AccountMonitor,
    relay_readings: RelayReadings,
    manual_relays: BTreeMap<String, ManualRelay>,
    web_sessions: BTreeMap<String, crate::agents::crypto::WebSession>,
    config: HudConfig,
    http_bridge_url: Option<String>,
    http_bridge_token: Option<String>,
    rail_collapsed: bool,
    /// Non-target screens' runtime rail collapse state, keyed by screen id.
    screen_collapsed: HashMap<String, bool>,
    /// Per-screen in-canvas drawer expansion, keyed by screen id.
    screen_drawer_open: HashMap<String, bool>,
    /// Host-provided monitor catalog the per-screen view is built from.
    monitors: Vec<MonitorInfoView>,
    screens: Vec<ScreenHudView>,
    hotkeys: Vec<HotkeyBindingStatus>,
    /// Throttle for persisting the session cache into the ledger DB.
    sessions_saved_at_ms: i64,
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
    account_refresh: Arc<tokio::sync::Mutex<()>>,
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
        let ledger_path = base_dir.map(|dir| dir.join("ledger.sqlite"));
        let history = history_path
            .as_deref()
            .and_then(load_history_from_path)
            .unwrap_or_default();
        let mut ledger = UsageLedger::load(ledger_path);
        ledger.set_retention_days(config.ledger_retention_days);
        // Rebuild the recent-session list instantly after a restart; scanner
        // deltas merge into these on the next pass.
        let now_ms = Utc::now().timestamp_millis();
        let restored_sessions: HashMap<String, SessionView> = ledger
            .load_sessions()
            .into_iter()
            .filter(|s| {
                s.source != SessionSource::Process
                    && now_ms - s.updated_at_ms < 2 * 3_600_000
            })
            .map(|s| (s.id.clone(), s))
            .collect();

        let (notify_tx, _) = broadcast::channel(64);
        let (notify_event_tx, _) = broadcast::channel(64);
        Self {
            inner: Arc::new(Mutex::new(HudStateInner {
                sessions: restored_sessions,
                approvals: HashMap::new(),
                native_receipts: Vec::new(),
                native_choices: HashMap::new(),
                always_allow: HashSet::new(),
                history,
                ledger,
                accounts: Vec::new(),
                account_monitor: AccountMonitor::new(base_dir.map(|dir| dir.join("quota-history.json"))),
                relay_readings: RelayReadings::default(),
                manual_relays: BTreeMap::new(),
                web_sessions: BTreeMap::new(),
                config,
                http_bridge_url: None,
                http_bridge_token: None,
                rail_collapsed: false,
                screen_collapsed: HashMap::new(),
                screen_drawer_open: HashMap::new(),
                monitors: Vec::new(),
                screens: Vec::new(),
                hotkeys: Vec::new(),
                sessions_saved_at_ms: 0,
            })),
            notify_tx,
            notify_event_tx,
            hook_exe_path,
            pipe_name: pipe_name.into(),
            config_path,
            history_path,
            account_refresh: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    pub fn set_http_bridge_info(&self, url: Option<String>, token: Option<String>) {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.http_bridge_url = url;
        guard.http_bridge_token = token;
        self.broadcast_locked(&mut guard);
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
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        self.build_snapshot_locked(&mut guard)
    }

    fn build_snapshot_locked(&self, guard: &mut HudStateInner) -> HudSnapshot {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut approvals: Vec<ApprovalRequest> = guard
            .approvals
            .values()
            .filter(|entry| crate::clients::client_enabled(&guard.config, entry.owner))
            .map(|entry| {
                *counts.entry(entry.request.session_id.as_str()).or_insert(0) += 1;
                entry.request.clone()
            })
            .collect();
        approvals.sort_by_key(|a| a.created_at_ms);
        let waiting_for_approval: HashSet<_> = approvals.iter().filter(|request| {
            !matches!(request.interaction, ApprovalInteraction::Question { .. })
        }).map(|request| request.session_id.as_str()).collect();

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
                    s.status = if waiting_for_approval.contains(s.id.as_str()) {
                        SessionStatus::WaitingApproval
                    } else {
                        SessionStatus::WaitingInput
                    };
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
        crate::clients::hide_disabled(&guard.config, &mut sessions);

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

        let usage = guard.ledger.summarize_with_relays(&guard.config, Some(&guard.relay_readings));

        // Throttled persistence of the session cache: scanner deltas rebuild the
        // HUD instantly after a restart without re-reading unchanged transcripts.
        let now_ms = Utc::now().timestamp_millis();
        if now_ms - guard.sessions_saved_at_ms > 10_000 && !guard.sessions.is_empty() {
            guard.sessions_saved_at_ms = now_ms;
            let cache: Vec<SessionView> = {
                let mut list: Vec<SessionView> = guard
                    .sessions
                    .values()
                    .filter(|s| s.source != SessionSource::Process)
                    .cloned()
                    .collect();
                list.sort_by_key(|a| std::cmp::Reverse(a.updated_at_ms));
                list.truncate(120);
                list
            };
            guard.ledger.save_sessions(&cache);
        }

        let mut config = guard.config.clone();
        config.relay_settings.extend(
            guard.manual_relays.iter().map(|(host, relay)| (host.clone(), relay.settings.clone())),
        );
        let mut account_analytics = guard.account_monitor.snapshot();
        project_manual_relays(&mut account_analytics.relays, &guard.manual_relays);
        HudSnapshot {
            generated_at_ms: Utc::now().timestamp_millis(),
            sessions,
            approvals,
            native_receipts: guard.native_receipts.iter().rev().filter(|receipt| {
                Utc::now().timestamp_millis() - receipt.decided_at_ms < 120_000
            }).cloned().collect(),
            config,
            hook_exe_path: self.hook_exe_path.clone(),
            pipe_name: self.pipe_name.clone(),
            history,
            rules,
            usage,
            accounts: guard.accounts.clone(),
            account_analytics,
            http_bridge_url: guard.http_bridge_url.clone(),
            http_bridge_token: guard.http_bridge_token.clone(),
            rail_collapsed: guard.rail_collapsed,
            screens: Self::build_screens_locked(guard),
            hotkeys: guard.hotkeys.clone(),
        }
    }

    fn broadcast_locked(&self, guard: &mut HudStateInner) {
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
        sanitize_visual_config(&mut guard.config);
        // Ledger pricing + retention limits.
        guard.config.fx_cny_per_usd = guard.config.fx_cny_per_usd.clamp(0.5, 100.0);
        guard.config.ledger_retention_days = guard.config.ledger_retention_days.clamp(7, 3650);
        guard
            .config
            .custom_prices
            .retain(|_, price| price.input.max(price.output).max(price.cache_read).max(price.cache_write) <= 100_000.0);
        if guard.config.custom_prices.len() > 500 {
            guard.config.custom_prices.clear();
        }
        guard
            .config
            .relay_multipliers
            .retain(|_, mult| (0.01..=100.0).contains(mult));
        let retention_days = guard.config.ledger_retention_days;
        guard.ledger.set_retention_days(retention_days);
        let updated = guard.config.clone();
        if let Some(path) = self.config_path.as_deref() {
            let _ = save_config_to_path(path, &updated);
        }
        self.broadcast_locked(&mut guard);
        updated
    }

    pub fn set_rail_collapsed(&self, collapsed: bool) -> bool {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        if guard.rail_collapsed == collapsed {
            return false;
        }
        guard.rail_collapsed = collapsed;
        self.broadcast_locked(&mut guard);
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
        self.broadcast_locked(&mut guard);
    }

    pub(crate) async fn lock_account_refresh(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.account_refresh.lock().await
    }







    pub(crate) fn set_account_quotas(&self, mut accounts: Vec<AccountQuotaView>, mut relays: RelayReadings) -> Vec<AccountQuotaView> {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let inner = &mut *guard;
        inner.account_monitor.set_relays(std::mem::take(&mut relays.views));
        inner.relay_readings = relays;
        inner.relay_readings.updated_at_ms = Utc::now().timestamp_millis();
        let notifications = inner.account_monitor.update(&mut accounts, &inner.accounts, &inner.ledger);
        guard.accounts.clone_from(&accounts);
        self.broadcast_locked(&mut guard);
        if !guard.config.dnd {
            for notification in notifications {
                self.emit_notification(notification);
            }
        }
        accounts
    }

    pub fn revoke_session_rule(&self, session_id: &str, tool_name: &str) -> HudSnapshot {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard
            .always_allow
            .remove(&(session_id.to_string(), tool_name.to_string()));
        self.broadcast_locked(&mut guard);
        self.build_snapshot_locked(&mut guard)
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
            self.broadcast_locked(&mut guard);
        }
        self.build_snapshot_locked(&mut guard)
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
            self.broadcast_locked(&mut guard);
        }
        self.build_snapshot_locked(&mut guard)
    }

    pub fn clear_history(&self) -> HudSnapshot {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.history.clear();
        if let Some(path) = self.history_path.as_deref() {
            let _ = save_history_to_path(path, &guard.history);
        }
        self.broadcast_locked(&mut guard);
        self.build_snapshot_locked(&mut guard)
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
                reply_preview,
                status_hint,
                source,
            } => {
                self.handle_lifecycle_with_reply(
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
                    reply_preview,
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
        let parent = delta.parent_session_id.clone();
        let agent = delta.agent;
        let session_id = delta.session_id.clone();
        let persist_meta = (delta.source != SessionSource::Process).then(|| {
            let proj = delta.cwd.as_deref().and_then(|c| std::path::Path::new(c).file_name()).and_then(|n| n.to_str()).map(str::to_string);
            (proj, delta.cwd.clone(), delta.title_hint.clone(), delta.client_surface.clone())
        });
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
        // Persist parent attribution for the per-session analytics joins.
        if let Some(parent) = parent {
            guard
                .ledger
                .record_session_facts(vec![(agent, session_id.clone(), None, Some(parent))]);
        }
        if let Some((proj, cwd, title, surf)) = persist_meta {
            guard.ledger.record_session_meta(agent, &session_id, proj.as_deref(), cwd.as_deref(), title.as_deref(), surf.as_deref());
        }
        if changed {
            self.broadcast_locked(&mut guard);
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
            self.broadcast_locked(&mut guard);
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
            return trimmed.chars().take(80).collect();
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
    let mut cfg: HudConfig = serde_json::from_str(&raw).ok()?;
    sanitize_visual_config(&mut cfg);
    Some(cfg)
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
            AgentKind::ClaudeCode,
            "allow-rule".into(),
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
            AgentKind::ClaudeCode,
            "timeout".into(),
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
