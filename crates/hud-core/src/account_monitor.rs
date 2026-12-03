use crate::agents::eco::plans_relays::RelayView;
use crate::agents::types::{AccountQuotaView, QuotaStatus};
use crate::ledger::UsageLedger;
use crate::protocol::{AgentKind, HudNotificationEvent, NotifyKind};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::PathBuf;

mod metrics;
mod plans;
pub(crate) mod status;
mod window;
pub use metrics::{
    WindowBudget, WindowBudgetStatus, WindowConsumed, WindowReplyRate, WindowSampling,
};
use plans::{plan_value, PlanValue};
use status::ServiceIncident;
use window::{infer_window_duration, window_duration};

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
const RESET_TOLERANCE: i64 = 90_000;
const STALE_AFTER: i64 = 10 * 60_000;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AccountAnalytics {
    pub accounts: BTreeMap<String, AccountDetail>,
    pub incidents: BTreeMap<String, ServiceIncident>,
    pub relays: Vec<RelayView>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AccountDetail {
    pub stale: bool,
    pub windows: Vec<WindowOutlook>,
    pub plan_value: Option<PlanValue>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WindowOutlook {
    pub burn_pct_per_hour: Option<f64>,
    pub exhaustion_at_ms: Option<i64>,
    pub cycle_estimate: bool,
    pub early_reset_at_ms: Option<i64>,
    /// Thinned usage samples over the retention window, oldest first — the
    /// frontend draws the quota-history line chart from these.
    #[serde(default)]
    pub history: Vec<QuotaSample>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_duration_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projected_pct: Option<f64>,
    #[serde(default)]
    pub runs_out_before_reset: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<WindowBudget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sampling: Option<WindowSampling>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_rate: Option<WindowReplyRate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumed: Option<WindowConsumed>,
}

/// One quota-history reading: usage percentage at a point in time.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct QuotaSample {
    pub at_ms: i64,
    pub used_pct: f64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Reading {
    at: i64,
    used: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct CompletedCycle {
    plan: Option<String>,
    peak_pct: f64,
    near_reset: bool,
    duration_ms: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct WindowHistory {
    samples: VecDeque<Reading>,
    resets_at_ms: Option<i64>,
    previous_cycles: VecDeque<CompletedCycle>,
    current_peak: f64,
    plan: Option<String>,
    early_reset_at_ms: Option<i64>,
}

pub(crate) struct AccountMonitor {
    history_path: Option<PathBuf>,
    history: BTreeMap<String, WindowHistory>,
    projection: AccountAnalytics,
    initial_read: bool,
    last_ledger_revision: u64,
}

impl AccountMonitor {
    pub(crate) fn new(history_path: Option<PathBuf>) -> Self {
        let history = history_path
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        Self {
            history_path,
            history,
            projection: AccountAnalytics::default(),
            initial_read: true,
            last_ledger_revision: u64::MAX,
        }
    }

    pub(crate) fn update(
        &mut self,
        reading: &mut [AccountQuotaView],
        previous: &[AccountQuotaView],
        ledger: &UsageLedger,
    ) -> Vec<HudNotificationEvent> {
        let now = Utc::now().timestamp_millis();
        self.projection.accounts.clear();
        let mut notifications = Vec::new();

        for account in reading.iter_mut() {
            let prior_good = previous.iter().find(|item| {
                item.id == account.id && (!item.windows.is_empty() || item.balance.is_some())
            });
            let fresh = matches!(account.status, QuotaStatus::Ok | QuotaStatus::RateLimited)
                && now - account.updated_at_ms < STALE_AFTER;
            if account.status != QuotaStatus::Ok && account.status != QuotaStatus::AuthRequired {
                if let Some(prior) = prior_good {
                    account.windows.clone_from(&prior.windows);
                    account.balance = prior.balance;
                    account.balance_currency.clone_from(&prior.balance_currency);
                    account.plan.clone_from(&prior.plan);
                    account.reset_credits.clone_from(&prior.reset_credits);
                    account.updated_at_ms = prior.updated_at_ms;
                }
            }
            let mut detail = AccountDetail {
                stale: !fresh && (!account.windows.is_empty() || account.balance.is_some()),
                ..Default::default()
            };
            let mut early_resets = Vec::new();
            let mut labels = HashSet::new();
            for window in &account.windows {
                // Repeated labels do not establish a stable per-window identity.
                if !labels.insert(&window.label)
                    || account
                        .windows
                        .iter()
                        .filter(|other| other.label == window.label)
                        .count()
                        > 1
                {
                    detail.windows.push(WindowOutlook::default());
                    continue;
                }
                let history = self
                    .history
                    .entry(history_key(&account.id, &window.label))
                    .or_default();
                let outdated = window.resets_at_ms.is_some_and(|reset| reset <= now);
                let span = infer_window_duration(account.agent, &window.label, window.resets_at_ms, now);
                if fresh
                    && !outdated
                    && history.observe(
                        window,
                        account.updated_at_ms,
                        account.plan.as_deref(),
                        span,
                    )
                {
                    early_resets.push(window.label.as_str());
                }
                let mut outlook = if detail.stale || outdated {
                    WindowOutlook { window_duration_ms: span, ..Default::default() }
                } else {
                    history.outlook(window, now, span)
                };
                if !detail.stale && !outdated {
                    metrics::enrich_window_metrics(account, window, &mut outlook, span, ledger, now);
                }
                outlook.history = history.series(now);
                detail.windows.push(outlook);
            }
            if !self.initial_read && !early_resets.is_empty() {
                let label = account
                    .account_label
                    .as_deref()
                    .unwrap_or(&account.provider);
                notifications.push(HudNotificationEvent {
                    kind: NotifyKind::QuotaEarlyReset,
                    agent: account.agent,
                    title: hud_l10n::tr!("quota.early_reset_notice", account = account.provider),
                    body: format!("{label} · {}", early_resets.join(" · ")),
                    high_risk: false,
                });
            }
            self.projection.accounts.insert(account.id.clone(), detail);
        }

        let counts = reading
            .iter()
            .filter(|a| a.status == QuotaStatus::Ok && !a.id.starts_with("relay:"))
            .fold(BTreeMap::new(), |mut cnt, account| {
                *cnt.entry(account.agent.cli_arg()).or_insert(0) += 1;
                cnt
            });
        for account in reading
            .iter()
            .filter(|a| a.status == QuotaStatus::Ok && !a.id.starts_with("relay:"))
        {
            let Some(detail) = self.projection.accounts.get_mut(&account.id) else {
                continue;
            };
            if !detail.stale && counts.get(account.agent.cli_arg()) == Some(&1) {
                detail.plan_value = plan_value(account, ledger, &self.history, now);
            }
        }

        self.initial_read = false;
        self.last_ledger_revision = ledger.revision();
        self.history.retain(|_, window| {
            window
                .samples
                .back()
                .is_some_and(|sample| sample.at >= now - 35 * DAY)
        });
        self.persist();
        notifications
    }

    pub(crate) fn snapshot(&self) -> AccountAnalytics {
        self.projection.clone()
    }

    /// Refreshes ledger-derived `reply_rate` and `consumed` metrics on active windows
    /// whenever the SQLite ledger revision advances between quota polls.
    pub(crate) fn refresh_usage_metrics(
        &mut self,
        accounts: &[AccountQuotaView],
        ledger: &UsageLedger,
    ) {
        let rev = ledger.revision();
        if rev == self.last_ledger_revision || accounts.is_empty() {
            return;
        }
        self.last_ledger_revision = rev;
        let now = Utc::now().timestamp_millis();
        for account in accounts {
            if account.agent == AgentKind::DeepSeek {
                continue;
            }
            let Some(detail) = self.projection.accounts.get_mut(&account.id) else {
                continue;
            };
            if detail.stale {
                continue;
            }
            for (window, outlook) in account.windows.iter().zip(detail.windows.iter_mut()) {
                let outdated = window.resets_at_ms.is_some_and(|reset| reset <= now);
                if outdated {
                    continue;
                }
                let span = outlook.window_duration_ms.or_else(|| {
                    infer_window_duration(account.agent, &window.label, window.resets_at_ms, now)
                });
                metrics::enrich_window_metrics(account, window, outlook, span, ledger, now);
            }
        }
    }

    pub(crate) fn set_relays(&mut self, relays: Vec<RelayView>) {
        self.projection.relays = relays;
    }

    pub(crate) fn set_incident(&mut self, agent: AgentKind, incident: Option<ServiceIncident>) {
        let key = agent.cli_arg().to_owned();
        match incident {
            Some(incident) => {
                self.projection.incidents.insert(key, incident);
            }
            None => {
                self.projection.incidents.remove(&key);
            }
        }
    }

    pub(crate) fn expire_incident(&mut self, agent: AgentKind) -> bool {
        let key = agent.cli_arg();
        let now = Utc::now().timestamp_millis();
        if self
            .projection
            .incidents
            .get(key)
            .is_some_and(|item| now - item.checked_at_ms > 15 * 60_000)
        {
            self.projection.incidents.remove(key);
            return true;
        }
        false
    }

    fn persist(&self) {
        if let Some(path) = self.history_path.as_ref() {
            let Ok(data) = serde_json::to_vec(&self.history) else {
                return;
            };
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let temp = path.with_extension("tmp");
            if std::fs::write(&temp, data).is_ok() {
                let _ = std::fs::rename(temp, path);
            }
        }
    }
}

fn history_key(account: &str, label: &str) -> String {
    format!("{account}\u{1f}{label}")
}
