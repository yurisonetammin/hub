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
        let mut key = self.pricing_fingerprint(config, relays);
        key.extend_from_slice(&self.revision.get().to_le_bytes());
        key.extend_from_slice(&config.daily_budget_usd.to_bits().to_le_bytes());
        if let Some(hit) = self.summary_cache.borrow_mut().get(&key) {
            return hit;
        }
        let ctx = self.price_ctx(config, relays);
        let summary = self.store.summarize(config.daily_budget_usd, &ctx);
        self.summary_cache.borrow_mut().put(key, summary.clone());
        summary
    }

    pub(crate) fn subscription_value(&self, agent: AgentKind, now_ms: i64) -> SubscriptionValue {
        self.store.subscription_value(agent, now_ms)
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision.get()
    }

    pub(crate) fn window_usage_metrics(
        &self,
        agent: AgentKind,
        model_scope: Option<&str>,
        window_start_ms: Option<i64>,
        now_ms: i64,
    ) -> analytics::window_metrics::LedgerWindowMetrics {
        self.store
            .window_usage_metrics(agent, model_scope, window_start_ms, now_ms)
    }

    pub(crate) fn statistics(
        &self,
        config: &HudConfig,
        relays: Option<&RelayReadings>,
        query: &StatisticsQuery,
    ) -> StatisticsResponse {
        let mut key = self.pricing_fingerprint(config, relays);
        key.extend_from_slice(&self.revision.get().to_le_bytes());
        key.extend_from_slice(format!("{query:?}").as_bytes());
        if let Some(hit) = self.stats_cache.borrow_mut().get(&key) {
            return hit;
        }
        let ctx = self.price_ctx(config, relays);
        let response = self.store.statistics(query, &ctx);
        self.stats_cache.borrow_mut().put(key, response.clone());
        response
    }

    pub(crate) fn session_refs(&self, config: &HudConfig, relays: Option<&RelayReadings>, limit: usize) -> Vec<SessionUsageRef> {
        let ctx = self.price_ctx(config, relays);
        self.store.session_refs(limit, &ctx, None)
    }

    pub(crate) fn client_session_refs(
        &self, config: &HudConfig, relays: Option<&RelayReadings>, limit: usize,
        client: &crate::clients::ClientDef,
    ) -> Vec<SessionUsageRef> {
        let ctx = self.price_ctx(config, relays);
        self.store.session_refs(limit, &ctx, Some(client))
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

    /// Exact byte fingerprint of every price-chain input that can change query
    /// results (region, FX, custom prices, relay multipliers, relay readings).
    fn pricing_fingerprint(&self, config: &HudConfig, relays: Option<&RelayReadings>) -> Vec<u8> {
        let mut key = Vec::new();
        key.push(match config.price_region {
            crate::protocol::PriceRegion::International => 0u8,
            crate::protocol::PriceRegion::China => 1,
        });
        key.extend_from_slice(&config.fx_cny_per_usd.to_bits().to_le_bytes());
        for (model, price) in &config.custom_prices {
            key.extend_from_slice(model.as_bytes());
            key.push(0);
            key.extend_from_slice(&price.input.to_bits().to_le_bytes());
            key.extend_from_slice(&price.output.to_bits().to_le_bytes());
            key.extend_from_slice(&price.cache_read.to_bits().to_le_bytes());
            key.extend_from_slice(&price.cache_write.to_bits().to_le_bytes());
            key.push(u8::from(matches!(
                price.currency,
                crate::protocol::PriceCurrency::Cny
            )));
        }
        for (host, mult) in &config.relay_multipliers {
            key.extend_from_slice(host.as_bytes());
            key.push(0);
            key.extend_from_slice(&mult.to_bits().to_le_bytes());
        }
        if let Some(relays) = relays {
            key.extend_from_slice(&relays.updated_at_ms.to_le_bytes());
        }
        key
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

    pub(crate) fn write_session_meta_batch(
        &mut self,
        rows: &[super::store::session_meta::SessionMetaWrite],
    ) -> usize {
        let written = self.store.write_session_meta_batch(rows);
        if written > 0 {
            self.bump_revision();
        }
        written
    }

    pub(crate) fn sessions_missing_meta(&self, days: i64, limit: usize) -> Vec<(AgentKind, String)> {
        self.store.sessions_missing_meta(days, limit)
    }

    pub(crate) fn known_session_agents(
        &self,
        days: i64,
    ) -> std::collections::HashMap<String, Vec<AgentKind>> {
        self.store.known_session_agents(days)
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
