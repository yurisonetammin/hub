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
            tokio::time::sleep(Duration::from_secs(60)).await;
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

/// Polls official account quotas across all 8 agent groups in parallel blocking tasks
/// and updates `HudStateManager`. Safe to invoke on-demand from Tauri commands.
pub async fn refresh_account_quotas_now(
    state: &HudStateManager,
    extra_homes: Vec<PathBuf>,
) -> Vec<AccountQuotaView> {
    let ctx = Arc::new(build_scan_context(extra_homes));
    type PollFn = fn(&ScanContext) -> Vec<AccountQuotaView>;
    let pollers: [PollFn; 8] = [
        agents::codex::poll_accounts,
        agents::antigravity::poll_accounts,
        agents::workbuddy::poll_accounts,
        agents::claude::poll_accounts,
        agents::cursor::poll_accounts,
        agents::opencode::poll_accounts,
        agents::gemini_cli::poll_accounts,
        agents::eco::poll_accounts,
    ];

    let mut handles = Vec::with_capacity(pollers.len());
    for poller in pollers {
        let ctx_clone = Arc::clone(&ctx);
        handles.push(tokio::task::spawn_blocking(move || poller(&ctx_clone)));
    }

    let mut accounts = Vec::new();
    for handle in handles {
        if let Ok(Ok(mut list)) = tokio::time::timeout(Duration::from_secs(20), handle).await {
            accounts.append(&mut list);
        }
    }

    accounts.sort_by(|a, b| {
        a.agent
            .cli_arg()
            .cmp(b.agent.cli_arg())
            .then_with(|| a.id.cmp(&b.id))
    });
    accounts.dedup_by(|a, b| a.id == b.id);

    state.set_account_quotas(accounts.clone());
    accounts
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
