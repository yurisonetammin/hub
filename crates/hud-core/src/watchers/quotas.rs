//! Account-quota refresh orchestration (split from `watchers.rs` for
//! file-size limits).
use super::{build_scan_context, HudStateManager};
use crate::agents::{self, types::{AccountQuotaView, ScanContext}};
use std::path::PathBuf;
use std::sync::Arc;

/// Serializes refreshes. Each provider group reads independently of the session watcher.
pub async fn refresh_account_quotas_now(
    state: &HudStateManager,
    extra_homes: Vec<PathBuf>,
) -> Vec<AccountQuotaView> {
    let _refresh = state.lock_account_refresh().await;
    let mut ctx_val = build_scan_context(extra_homes);
    ctx_val.web_sessions = state.web_sessions();
    let ctx = Arc::new(ctx_val);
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

    let ok_agents: std::collections::HashSet<_> = accounts
        .iter()
        .filter(|a| matches!(a.status, crate::agents::types::QuotaStatus::Ok | crate::agents::types::QuotaStatus::RateLimited))
        .map(|a| a.agent)
        .collect();
    accounts.retain(|a| {
        !(ok_agents.contains(&a.agent)
            && a.status == crate::agents::types::QuotaStatus::AuthRequired
            && a.windows.is_empty()
            && a.balance.is_none())
    });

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
