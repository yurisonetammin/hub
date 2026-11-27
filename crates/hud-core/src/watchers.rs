use crate::account_monitor::status;
use crate::agents::{
    self,
    types::{AccountQuotaView, ScanContext, ScanOutput, SessionDelta, TrackerState},
};
use crate::protocol::{AgentKind, SessionSource, SessionStatus};
use crate::state::HudStateManager;
use chrono::Utc;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub type ProcessProbeFn = Arc<dyn Fn() -> Vec<(AgentKind, u32, String)> + Send + Sync>;
pub type WslHomesProbeFn = Arc<dyn Fn() -> Vec<PathBuf> + Send + Sync>;

pub fn build_scan_context(extra_homes: Vec<PathBuf>) -> ScanContext {
    ScanContext::from_env(extra_homes, Utc::now().timestamp_millis())
}

pub fn start_watchers(
    state: HudStateManager,
    process_probe: ProcessProbeFn,
    wsl_homes_probe: WslHomesProbeFn,
) {
    let session_state = state.clone();
    let session_wsl = Arc::clone(&wsl_homes_probe);
    tokio::spawn(async move {
        let mut tracker = TrackerState::default();
        loop {
            scan_once(&session_state, &mut tracker, &process_probe, &session_wsl);
            session_state.prune_and_age_sessions();
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });

    let status_state = state.clone();
    tokio::spawn(async move {
        loop {
            let mut checks = tokio::task::JoinSet::new();
            for page in status::STATUS_PAGES {
                checks.spawn_blocking(move || (page.agent, status::check(page)));
            }
            while let Some(result) = checks.join_next().await {
                match result {
                    Ok((agent, Ok(incident))) => status_state.set_service_incident(agent, incident),
                    Ok((agent, Err(()))) => status_state.expire_service_incident(agent),
                    Err(_) => {}
                }
            }
            tokio::time::sleep(status::INTERVAL).await;
        }
    });

    let quota_state = state;
    let quota_wsl = wsl_homes_probe;
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        loop {
            let extra_homes = if quota_state.config().wsl_scan_enabled {
                quota_wsl()
            } else {
                Vec::new()
            };
            let _ = refresh_account_quotas_now(&quota_state, extra_homes).await;
            let active = quota_state.snapshot().sessions.iter().any(|session| session.status == SessionStatus::Running && session.source != SessionSource::Process);
            let interval = if active { 120 } else { 180 };
            let jitter = uuid::Uuid::new_v4().as_bytes()[0] as u64 % 31;
            tokio::time::sleep(Duration::from_secs(interval + jitter)).await;
        }
    });
}

fn scan_once(
    state: &HudStateManager,
    tracker: &mut TrackerState,
    process_probe: &ProcessProbeFn,
    wsl_homes_probe: &WslHomesProbeFn,
) {
    let extra_homes = if state.config().wsl_scan_enabled {
        wsl_homes_probe()
    } else {
        Vec::new()
    };
    let ctx = build_scan_context(extra_homes);
    let mut combined = ScanOutput::default();

    combined.extend(agents::codex::scan(&ctx, tracker));
    combined.extend(agents::antigravity::scan(&ctx, tracker));
    combined.extend(agents::workbuddy::scan(&ctx, tracker));
    combined.extend(agents::claude::scan(&ctx, tracker));
    combined.extend(agents::cursor::scan(&ctx, tracker));
    combined.extend(agents::opencode::scan(&ctx, tracker));
    combined.extend(agents::gemini_cli::scan(&ctx, tracker));
    combined.extend(agents::eco::scan(&ctx, tracker));

    for usage in combined.usages {
        state.record_usage_delta(usage);
    }
    for session in combined.sessions {
        state.apply_session_delta(session);
    }

    for (agent, pid, proc_name) in process_probe() {
        let mut delta = SessionDelta::new(
            agent,
            format!("proc-{}-{}", agent.cli_arg(), pid),
            SessionStatus::Running,
            format!("检测到本地进程 {proc_name} (PID {pid})"),
            ctx.now_ms,
        );
        delta.pid = Some(pid);
        delta.title_hint = Some(format!("{} (进程监听)", agent.label()));
        delta.source = SessionSource::Process;
        state.apply_session_delta(delta);
    }
}

/// Serializes refreshes. Each provider group reads independently of the session watcher.
pub async fn refresh_account_quotas_now(
    state: &HudStateManager,
    extra_homes: Vec<PathBuf>,
) -> Vec<AccountQuotaView> {
    let _refresh = state.lock_account_refresh().await;
    let ctx = Arc::new(build_scan_context(extra_homes));
    type PollFn = fn(&ScanContext) -> Vec<AccountQuotaView>;
    let pollers: [PollFn; 7] = [
        agents::codex::poll_accounts,
        agents::antigravity::poll_accounts,
        agents::workbuddy::poll_accounts,
        agents::claude::poll_accounts,
        agents::cursor::poll_accounts,
        agents::opencode::poll_accounts,
        agents::gemini_cli::poll_accounts,
    ];

    let mut handles = tokio::task::JoinSet::new();
    for poller in pollers.into_iter().chain(agents::eco::ACCOUNT_POLLERS.iter().copied()) {
        let ctx_clone = Arc::clone(&ctx);
        handles.spawn_blocking(move || poller(&ctx_clone));
    }
    if let Some(cookie) = state.cursor_web_cookie() {
        let now_ms = ctx.now_ms;
        handles.spawn_blocking(move || vec![agents::cursor::account::poll_web_account(&cookie, now_ms)]);
    }

    let relay_context = Arc::clone(&ctx);
    let relay_settings = state.config().relay_settings;
    let manual_relays = state.manual_relays();
    let relay_poll = tokio::task::spawn_blocking(move || {
        agents::eco::plans_relays::poll(&relay_context, &relay_settings, &manual_relays)
    });

    let mut accounts = Vec::new();
    while let Some(handle) = handles.join_next().await {
        if let Ok(mut list) = handle {
            accounts.append(&mut list);
        }
    }
    let mut relays = relay_poll.await.unwrap_or_default();
    accounts.append(&mut relays.accounts);

    accounts.sort_by(|a, b| {
        a.agent
            .cli_arg()
            .cmp(b.agent.cli_arg())
            .then_with(|| a.id.cmp(&b.id))
            .then_with(|| quota_status_rank(a.status).cmp(&quota_status_rank(b.status)))
            .then_with(|| a.provider.cmp(&b.provider))
    });
    accounts.dedup_by(|a, b| a.id == b.id);

    state.set_account_quotas(accounts, relays)
}

fn quota_status_rank(status: crate::agents::types::QuotaStatus) -> u8 {
    use crate::agents::types::QuotaStatus::{AuthRequired, Error, Ok, RateLimited, Unavailable};
    match status {
        Ok | RateLimited => 0,
        Unavailable => 1,
        AuthRequired | Error => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::DEFAULT_PIPE_NAME;

    #[tokio::test]
    async fn refresh_account_quotas_updates_snapshot() {
        let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
        let list = refresh_account_quotas_now(&mgr, Vec::new()).await;
        assert_eq!(mgr.snapshot().accounts.len(), list.len());
    }
}
