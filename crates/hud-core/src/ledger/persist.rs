//! Query and persistence methods on `UsageLedger` (split for file-size limits).
use super::analytics;
use crate::agents::eco::plans_relays::RelayReadings;
use crate::agents::types::FileCursor;
use crate::protocol::{
    AgentKind, HeatmapResponse, HudConfig, PriceListResponse, SessionUsageDetail, SessionUsageRef,
    SessionView, StatisticsQuery, StatisticsResponse, UsageSummary,
};
use super::{SubscriptionValue, UsageLedger};
use chrono::Utc;
use std::path::PathBuf;

impl UsageLedger {
    // ---------------------------------------------------------- query surface

    pub fn summarize(&self, daily_budget_usd: f64) -> UsageSummary {
        self.summarize_with_relays(
            &HudConfig::default(), None,
        ) /* budget override handled below */
        .with_budget(daily_budget_usd)
    }

    pub(crate) fn summarize_with_relays(
        &self,
        config: &HudConfig,
        relays: Option<&RelayReadings>,
    ) -> UsageSummary {
        let ctx = self.price_ctx(config, relays);
        self.store.summarize(config.daily_budget_usd, &ctx)
    }

    pub(crate) fn subscription_value(&self, agent: AgentKind, now_ms: i64) -> SubscriptionValue {
        self.store.subscription_value(agent, now_ms)
    }

    pub(crate) fn statistics(&self, config: &HudConfig, relays: Option<&RelayReadings>, query: &StatisticsQuery) -> StatisticsResponse {
        let ctx = self.price_ctx(config, relays);
        self.store.statistics(query, &ctx)
    }

    pub(crate) fn session_refs(&self, config: &HudConfig, relays: Option<&RelayReadings>, limit: usize) -> Vec<SessionUsageRef> {
        let ctx = self.price_ctx(config, relays);
        self.store.session_refs(limit, &ctx)
    }

    pub(crate) fn session_detail(
        &self, config: &HudConfig, relays: Option<&RelayReadings>,
        agent: AgentKind, session_id: &str,
    ) -> Option<SessionUsageDetail> {
        let ctx = self.price_ctx(config, relays);
        self.store.session_detail(agent, session_id, &ctx)
    }

    pub(crate) fn heatmap(&self, config: &HudConfig, relays: Option<&RelayReadings>) -> HeatmapResponse {
        let ctx = self.price_ctx(config, relays);
        self.store.heatmap(&ctx)
    }

    pub(crate) fn price_list(
        &self, config: &HudConfig, relays: Option<&RelayReadings>,
        relay_hosts: &[(String, f64)],
    ) -> PriceListResponse {
        let ctx = self.price_ctx(config, relays);
        self.store.price_list(&ctx, relay_hosts)
    }

    pub fn export_csv(&self) -> String {
        self.export_csv_with_relays(&HudConfig::default(), None)
    }

    pub(crate) fn export_csv_with_relays(&self, config: &HudConfig, relays: Option<&RelayReadings>) -> String {
        let ctx = self.price_ctx(config, relays);
        self.store.export_csv(&ctx)
    }

    fn price_ctx<'a>(&self, config: &'a HudConfig, relays: Option<&'a RelayReadings>) -> analytics::PriceCtx<'a> {
        analytics::PriceCtx {
            custom_prices: &config.custom_prices,
            relay_multipliers: &config.relay_multipliers,
            relays,
            region: config.price_region,
            fx_cny_per_usd: config.fx_cny_per_usd,
        }
    }

    // -------------------------------------------------- watcher persistence

    // -------------------------------------------------- watcher persistence

    pub fn save_cursors(&self, cursors: &[(PathBuf, FileCursor)]) {
        self.store.save_cursors(cursors);
    }

    pub fn load_cursors(&self) -> Vec<(PathBuf, FileCursor)> {
        self.store.load_cursors()
    }

    pub fn save_blob(&self, key: &str, value: &str) {
        self.store.set_meta(key, value);
    }

    pub fn load_blob(&self, key: &str) -> Option<String> {
        self.store.get_meta(key)
    }

    pub fn delete_blob(&self, key: &str) {
        self.store.delete_meta(key);
    }

    pub fn save_sessions(&self, sessions: &[SessionView]) {
        self.store.save_sessions(sessions);
    }

    pub fn load_sessions(&self) -> Vec<SessionView> {
        self.store.load_sessions()
    }

    pub fn compact(&mut self) {
        self.store.vacuum();
    }

    pub(super) fn prune_if_due(&mut self) {
        let now = Utc::now().timestamp_millis();
        if now < self.next_prune_ms {
            return;
        }
        self.next_prune_ms = now + super::PRUNE_INTERVAL_MS;
        let cutoff = now - self.retention_days as i64 * 86_400_000;
        self.store.prune_older_than(cutoff);
    }
}
