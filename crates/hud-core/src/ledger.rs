//! Usage ledger facade.
//!
//! Storage is an embedded SQLite database (`ledger.sqlite`, see [`store`]); the
//! legacy append-only `ledger.jsonl` is imported once on first launch. Costs are
//! never stored — every query re-prices rows through [`pricing`], so custom
//! prices, relay multipliers and region changes re-price history instantly.
use crate::agents::registry;
use crate::agents::types::{UsageDelta, UsageMark};
use crate::protocol::{
    AgentKind, StatisticsResponse, UsageRecord, UsageSummary,
};
use chrono::Utc;
use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

mod analytics;
mod list_prices;
mod lru;
mod pricing;
mod persist;
pub(crate) mod store;

pub use crate::agents::registry::model_rate_per_1m;
pub use pricing::{context_window_for, estimate_cost_usd, estimate_cost_usd_detailed};

pub(crate) struct SubscriptionValue {
    pub usd: f64,
    pub partial: bool,
}

pub struct UsageLedger {
    store: store::UsageStore,
    retention_days: u32,
    next_prune_ms: i64,
    /// Bumped on every write so cached query results can be invalidated.
    revision: Cell<u64>,
    summary_cache: RefCell<lru::LruCache<UsageSummary>>,
    stats_cache: RefCell<lru::LruCache<StatisticsResponse>>,
}

impl UsageLedger {
    /// Opens (and migrates) the ledger database. `path` points at
    /// `ledger.sqlite`; when absent an in-memory store is used (tests).
    pub fn load(path: Option<PathBuf>) -> Self {
        let store = match path {
            Some(ref p) => store::UsageStore::open(p)
                .unwrap_or_else(|err| {
                    tracing::error!("failed to open ledger at {}: {err}", p.display());
                    store::UsageStore::open_in_memory().expect("in-memory ledger")
                }),
            None => store::UsageStore::open_in_memory().expect("in-memory ledger"),
        };
        let mut ledger = Self {
            store,
            retention_days: 365,
            next_prune_ms: Utc::now().timestamp_millis() + PRUNE_INTERVAL_MS,
            revision: Cell::new(0),
            summary_cache: RefCell::new(lru::LruCache::new()),
            stats_cache: RefCell::new(lru::LruCache::new()),
        };
        if let Some(ref p) = path {
            let legacy = p.with_file_name("ledger.jsonl");
            ledger.import_legacy_jsonl(&legacy);
        }
        ledger.prune_if_due();
        ledger
    }

    /// One-time import of the legacy JSONL ledger (record shape compatible).
    fn import_legacy_jsonl(&mut self, path: &Path) {
        if self.store.get_meta("jsonl_imported").is_some() {
            return;
        }
        self.store.set_meta("jsonl_imported", "1");
        let Ok(file) = File::open(path) else { return };
        let cutoff_ms = Utc::now().timestamp_millis() - self.retention_days as i64 * 86_400_000;
        let mut batch: Vec<store::EventRow> = Vec::new();
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(rec) = serde_json::from_str::<UsageRecord>(trimmed) else { continue };
            if rec.timestamp_ms < cutoff_ms {
                continue;
            }
            batch.push(record_to_row(rec));
            if batch.len() >= 500 {
                self.store.write_events(&batch);
                batch.clear();
            }
        }
        self.store.write_events(&batch);
        // Keep the file around as a backup under a new name.
        let _ = std::fs::rename(path, path.with_extension("jsonl.imported"));
        tracing::info!("imported legacy ledger.jsonl into SQLite");
    }

    pub fn set_retention_days(&mut self, days: u32) {
        self.retention_days = days.clamp(7, 3650);
        self.bump_revision();
    }

    pub fn record(
        &mut self, event_key: String, timestamp_ms: i64, agent: AgentKind, session_id: String,
        project: String, model: String, input_tokens: u64, output_tokens: u64,
        cache_read_tokens: u64, cache_write_tokens: u64,
    ) -> bool {
        self.record_detailed(
            event_key, timestamp_ms, agent, session_id, project, model,
            input_tokens, output_tokens, 0, cache_read_tokens, cache_write_tokens,
            None, false, None, None, false,
        )
    }

    pub fn record_delta(&mut self, d: UsageDelta) -> bool {
        if d.input_tokens == 0 && d.output_tokens == 0 && d.reasoning_tokens == 0
            && d.cache_read_tokens == 0 && d.cache_write_tokens == 0
        {
            return false;
        }
        let cutoff_ms = Utc::now().timestamp_millis() - self.retention_days as i64 * 86_400_000;
        if d.timestamp_ms < cutoff_ms {
            return false;
        }
        let row = store::EventRow {
            agent: d.agent,
            session_id: d.session_id,
            event_key: d.event_key,
            timestamp_ms: d.timestamp_ms,
            project: d.project,
            model: d.model,
            provider: d.model_provider,
            is_local_free: d.is_local_free,
            tokens: protocol_tokens(
                d.input_tokens, d.output_tokens, d.reasoning_tokens,
                d.cache_read_tokens, d.cache_write_tokens,
            ),
            duration_ms: d.duration_ms,
            context_window: d.context_window,
            compacted: d.compacted,
            tools: d.tools,
        };
        let inserted = self.normalize_row(row) > 0;
        self.prune_if_due();
        inserted
    }

    pub fn record_detailed(
        &mut self, event_key: String, timestamp_ms: i64, agent: AgentKind, session_id: String,
        project: String, model: String, input_tokens: u64, output_tokens: u64,
        reasoning_tokens: u64, cache_read_tokens: u64, cache_write_tokens: u64,
        model_provider: Option<String>, is_local_free: bool, duration_ms: Option<u64>,
        context_window: Option<u64>, compacted: bool,
    ) -> bool {
        if input_tokens == 0 && output_tokens == 0 && reasoning_tokens == 0
            && cache_read_tokens == 0 && cache_write_tokens == 0
        {
            return false;
        }
        let cutoff_ms = Utc::now().timestamp_millis() - self.retention_days as i64 * 86_400_000;
        if timestamp_ms < cutoff_ms {
            return false;
        }
        let row = store::EventRow {
            agent,
            session_id,
            event_key,
            timestamp_ms,
            project,
            model,
            provider: model_provider,
            is_local_free,
            tokens: protocol_tokens(input_tokens, output_tokens, reasoning_tokens, cache_read_tokens, cache_write_tokens),
            duration_ms,
            context_window,
            compacted,
            tools: Vec::new(),
        };
        let inserted = self.normalize_row(row) > 0;
        self.bump_revision();
        self.prune_if_due();
        inserted
    }

    fn bump_revision(&self) {
        self.revision.set(self.revision.get() + 1);
    }

    /// Normalizes and writes a prepared row in place; returns whether a new row
    /// was inserted.
    fn normalize_row(&mut self, mut row: store::EventRow) -> usize {
        if row.project.trim().is_empty() {
            row.project = "未知项目".into();
        }
        if row.model.trim().is_empty() {
            row.model = registry::descriptor(row.agent).default_model.into();
        }
        self.store.write_events(std::slice::from_ref(&row))
    }

    /// Batch insert for a watcher pass: one transaction per scan round.
    pub fn record_deltas(&mut self, deltas: Vec<UsageDelta>) -> usize {
        if deltas.is_empty() {
            return 0;
        }
        let cutoff_ms = Utc::now().timestamp_millis() - self.retention_days as i64 * 86_400_000;
        let mut rows: Vec<store::EventRow> = Vec::with_capacity(deltas.len());
        for d in deltas {
            if d.input_tokens == 0 && d.output_tokens == 0 && d.reasoning_tokens == 0
                && d.cache_read_tokens == 0 && d.cache_write_tokens == 0
            {
                continue;
            }
            if d.timestamp_ms < cutoff_ms {
                continue;
            }
            rows.push(store::EventRow {
                agent: d.agent,
                session_id: d.session_id,
                event_key: d.event_key,
                timestamp_ms: d.timestamp_ms,
                project: d.project,
                model: d.model,
                provider: d.model_provider,
                is_local_free: d.is_local_free,
                tokens: protocol_tokens(
                    d.input_tokens, d.output_tokens, d.reasoning_tokens,
                    d.cache_read_tokens, d.cache_write_tokens,
                ),
                duration_ms: d.duration_ms,
                context_window: d.context_window,
                compacted: d.compacted,
                tools: d.tools,
            });
        }
        for row in rows.iter_mut() {
            if row.project.trim().is_empty() {
                row.project = "未知项目".into();
            }
            if row.model.trim().is_empty() {
                row.model = registry::descriptor(row.agent).default_model.into();
            }
        }
        let inserted = self.store.write_events(&rows);
        if inserted > 0 {
            self.bump_revision();
        }
        self.prune_if_due();
        inserted
    }

    /// Persists turn-boundary marks (prompt starts / compaction events).
    pub fn record_marks(&mut self, marks: Vec<UsageMark>) {
        let rows: Vec<store::MarkRow> = marks
            .into_iter()
            .filter(|m| m.at_ms > 0)
            .map(|m| store::MarkRow { agent: m.agent, session_id: m.session_id, at_ms: m.at_ms, kind: m.kind })
            .collect();
        self.store.write_marks(&rows);
        self.bump_revision();
    }

    /// Records session facts (project + parent attribution) for analytics joins.
    pub fn record_session_facts(
        &mut self,
        rows: Vec<(AgentKind, String, Option<String>, Option<String>)>,
    ) {
        let refs: Vec<(AgentKind, &str, Option<&str>, Option<&str>)> = rows
            .iter()
            .map(|(a, s, p, parent)| (*a, s.as_str(), p.as_deref(), parent.as_deref()))
            .collect();
        self.store.write_session_mapping(&refs);
        self.bump_revision();
    }

    pub fn record_session_meta(&mut self, agent: AgentKind, session_id: &str, project: Option<&str>, cwd: Option<&str>, title: Option<&str>, surface: Option<&str>) {
        self.store.write_session_meta(agent, session_id, project, cwd, title, surface);
    }
    pub fn session_meta(&self, agent: AgentKind, session_id: &str) -> Option<(Option<String>, Option<String>, Option<String>)> {
        self.store.read_session_meta(agent, session_id)
    }

    pub fn clear(&mut self) {
        self.store.clear_usage();
        self.bump_revision();
    }

}

const PRUNE_INTERVAL_MS: i64 = 6 * 3_600_000;

fn protocol_tokens(
    input: u64, output: u64, reasoning: u64, cache_read: u64, cache_write: u64,
) -> crate::protocol::TokenBreakdown {
    crate::protocol::TokenBreakdown { input, output, reasoning, cache_read, cache_write }
}

fn record_to_row(rec: UsageRecord) -> store::EventRow {
    store::EventRow {
        agent: rec.agent,
        session_id: rec.session_id,
        event_key: rec.event_key,
        timestamp_ms: rec.timestamp_ms,
        project: rec.project,
        model: rec.model,
        provider: rec.model_provider,
        is_local_free: rec.is_local_free,
        tokens: protocol_tokens(
            rec.input_tokens, rec.output_tokens, rec.reasoning_tokens,
            rec.cache_read_tokens, rec.cache_write_tokens,
        ),
        duration_ms: rec.duration_ms,
        context_window: rec.context_window,
        compacted: rec.compacted,
        tools: Vec::new(),
    }
}

impl UsageSummary {
    fn with_budget(mut self, budget: f64) -> UsageSummary {
        let safe = budget.max(0.01);
        self.daily_budget_usd = safe;
        self.budget_ratio = self.today_cost_usd / safe;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{HudConfig, PriceRegion, StatisticsQuery};
    use chrono::{DateTime, Local};
    use tempfile::TempDir;

    #[test]
    fn pricing_local_free_and_deduplication_survive_reload() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("ledger.sqlite");
        let mut ledger = UsageLedger::load(Some(path.clone()));
        let now = Utc::now().timestamp_millis();

        assert!(ledger.record_detailed(
            "evt-1".into(), now, AgentKind::ClaudeCode, "s1".into(), "Agent HUD".into(),
            "claude-sonnet-4".into(), 100_000, 20_000, 10_000, 50_000, 0,
            Some("anthropic".into()), false, Some(2400), Some(200_000), false,
        ));
        // Same event key re-emitted: no *new* row, but the row is updated in
        // place (upsert-with-delta, needed for streaming counter growth).
        assert!(!ledger.record(
            "evt-1".into(), now, AgentKind::ClaudeCode, "s1".into(), "Agent HUD".into(),
            "claude-sonnet-4".into(), 100_000, 20_000, 50_000, 0,
        ));
        assert!(ledger.record_detailed(
            "evt-local".into(), now, AgentKind::Codex, "s2".into(), "Local".into(),
            "qwen3-coder:30b".into(), 50_000, 10_000, 0, 0, 0,
            Some("ollama".into()), true, Some(800), Some(32_768), true,
        ));

        let summary = ledger.summarize(10.0);
        assert_eq!(summary.daily.len(), 30);
        // evt-1 updated to (100k + 20k + 0 + 50k) = 170k, evt-local adds 60k.
        assert_eq!(summary.today_tokens, 230_000);
        assert!(summary.today_cost_usd > 0.0);
        assert!(ledger.export_csv().contains("ollama,true"));
        // Reload: data persists in SQLite (30-day window covers today).
        let reloaded = UsageLedger::load(Some(path));
        assert_eq!(reloaded.summarize(10.0).last_30d_tokens, 230_000);
    }

    #[test]
    fn marks_and_session_facts_round_trip() {
        let dir = TempDir::new().unwrap();
        let mut ledger = UsageLedger::load(Some(dir.path().join("ledger.sqlite")));
        let now = Utc::now().timestamp_millis();
        ledger.record_detailed(
            "m1".into(), now, AgentKind::ClaudeCode, "sess".into(), "P".into(),
            "claude-sonnet-4".into(), 1_000, 100, 0, 0, 0, None, false, None, None, false,
        );
        ledger.record_marks(vec![
            UsageMark::prompt(AgentKind::ClaudeCode, "sess", now - 1_000),
            UsageMark::compaction(AgentKind::ClaudeCode, "sess", now - 500),
        ]);
        ledger.record_session_facts(vec![(AgentKind::ClaudeCode, "sess".into(), None, Some("parent".into()))]);
        ledger.record_session_meta(
            AgentKind::ClaudeCode, "sess", Some("Agent HUD"),
            Some(r"E:\agentgongztai\Agent HUD"), Some("Fix hover panel"), Some("Desktop"),
        );

        let config = HudConfig::default();
        let detail = ledger.session_detail(&config, None, AgentKind::ClaudeCode, "sess").unwrap();
        assert_eq!(detail.turns_by, "prompt");
        assert_eq!(detail.turns.len(), 1);
        assert!(detail.turns[0].compacted);
        let refs = ledger.session_refs(&config, None, 10);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].parent_session_id.as_deref(), Some("parent"));
        assert_eq!(refs[0].title.as_deref(), Some("Fix hover panel"));
        assert_eq!(refs[0].cwd.as_deref(), Some(r"E:\agentgongztai\Agent HUD"));
        assert_eq!(refs[0].client_surface.as_deref(), Some("Desktop"));
        assert_eq!(refs[0].turn_bars, vec![1_100]);
        assert_eq!(refs[0].context_used, 1_000);
    }

    #[test]
    fn legacy_jsonl_is_imported_once() {
        let dir = TempDir::new().unwrap();
        let jsonl = dir.path().join("ledger.jsonl");
        let now = Utc::now().timestamp_millis();
        std::fs::write(
            &jsonl,
            format!(
                "{{\"id\":\"x\",\"event_key\":\"legacy-1\",\"timestamp_ms\":{now},\"date\":\"2026-01-01\",\"agent\":\"claude_code\",\"session_id\":\"s\",\"project\":\"p\",\"model\":\"claude-sonnet-4\",\"input_tokens\":1000,\"output_tokens\":100,\"reasoning_tokens\":0,\"cache_read_tokens\":0,\"cache_write_tokens\":0,\"cost_usd\":0.01}}\n"
            ),
        )
        .unwrap();
        let ledger = UsageLedger::load(Some(dir.path().join("ledger.sqlite")));
        assert_eq!(ledger.summarize(10.0).last_30d_tokens, 1_100);
        assert!(jsonl.with_extension("jsonl.imported").exists());
        // Second load: import marker prevents duplicates.
        let mut again = UsageLedger::load(Some(dir.path().join("ledger.sqlite")));
        again.record_deltas(Vec::new());
        assert_eq!(again.summarize(10.0).last_30d_tokens, 1_100);
    }

    #[test]
    fn custom_prices_reprice_history() {
        let dir = TempDir::new().unwrap();
        let mut ledger = UsageLedger::load(Some(dir.path().join("ledger.sqlite")));
        let now = Utc::now().timestamp_millis();
        ledger.record_detailed(
            "c1".into(), now, AgentKind::ClaudeCode, "s".into(), "P".into(),
            "claude-sonnet-4".into(), 1_000_000, 0, 0, 0, 0,
            Some("anthropic".into()), false, None, None, false,
        );
        let mut config = HudConfig::default();
        let base = ledger.summarize_with_relays(&config, None).today_cost_usd;
        config.custom_prices.insert(
            "claude-sonnet-4".into(),
            crate::protocol::CustomPrice {
                currency: crate::protocol::PriceCurrency::Usd,
                input: 100.0, output: 100.0, cache_read: 100.0, cache_write: 100.0,
            },
        );
        let repriced = ledger.summarize_with_relays(&config, None).today_cost_usd;
        assert!(repriced > base && (repriced - 100.0).abs() < 1e-6);
    }

    #[test]
    fn local_free_calls_cost_zero_across_views() {
        let dir = TempDir::new().unwrap();
        let mut ledger = UsageLedger::load(Some(dir.path().join("ledger.sqlite")));
        let now = Utc::now().timestamp_millis();

        // One paid call, one local (Ollama) call.
        ledger.record_detailed(
            "paid".into(), now, AgentKind::ClaudeCode, "s1".into(), "P".into(),
            "claude-sonnet-4".into(), 1_000_000, 0, 0, 0, 0,
            Some("anthropic".into()), false, None, None, false,
        );
        ledger.record_detailed(
            "local".into(), now, AgentKind::Codex, "s2".into(), "Local".into(),
            "qwen3:30b".into(), 1_000_000, 100_000, 0, 0, 0,
            Some("ollama".into()), true, None, None, false,
        );

        let summary = ledger.summarize(10.0);
        let paid_only = summary.today_cost_usd;
        assert!(paid_only > 0.0);
        // The local 1M-token call must contribute exactly $0.
        let mut config = HudConfig::default();
        config.custom_prices.insert(
            "claude-sonnet-4".into(),
            crate::protocol::CustomPrice {
                currency: crate::protocol::PriceCurrency::Usd,
                input: 3.0, output: 15.0, cache_read: 0.0, cache_write: 0.0,
            },
        );
        let summary = ledger.summarize_with_relays(&config, None);
        assert!((summary.today_cost_usd - 3.0).abs() < 1e-9, "local rows must be free");

        let stats = ledger.statistics(&config, None, &StatisticsQuery::default());
        assert!((stats.totals.cost_usd - 3.0).abs() < 1e-9);

        let refs = ledger.session_refs(&config, None, 10);
        let local_ref = refs.iter().find(|r| r.session_id == "s2").expect("local session");
        assert!((local_ref.cost_usd).abs() < 1e-12);

        let prices = ledger.price_list(&config, None, &[]);
        let local_entry = prices.entries.iter().find(|e| e.model == "qwen3:30b").expect("entry");
        assert!((local_entry.input + local_entry.output).abs() < 1e-12);
    }

    #[test]
    fn summary_cache_invalidates_on_new_writes() {
        let dir = TempDir::new().unwrap();
        let mut ledger = UsageLedger::load(Some(dir.path().join("ledger.sqlite")));
        let now = Utc::now().timestamp_millis();
        let before = ledger.summarize(10.0).today_tokens;
        ledger.record_detailed(
            "k".into(), now, AgentKind::ClaudeCode, "s".into(), "P".into(),
            "claude-sonnet-4".into(), 7_000, 0, 0, 0, 0,
            None, false, None, None, false,
        );
        let after = ledger.summarize(10.0).today_tokens;
        assert_eq!(after, before + 7_000);
    }

    #[test]
    fn tiered_pricing_activates_above_catalog_threshold() {
        // claude-haiku-5-5 carries a >100_001-prompt tier in the catalog.
        let dir = TempDir::new().unwrap();
        let mut ledger = UsageLedger::load(Some(dir.path().join("ledger.sqlite")));
        let now = Utc::now().timestamp_millis();
        ledger.record_detailed(
            "t1".into(), now, AgentKind::ClaudeCode, "s".into(), "P".into(),
            "claude-haiku-5-5".into(), 150_000, 0, 0, 0, 0,
            Some("anthropic".into()), false, None, Some(150_000), false,
        );
        // Largest prompt seen drives the tier for the model aggregate.
        let base = ledger.summarize(10.0).today_cost_usd;
        assert!(base > 0.0);
        // Below tier: the plain catalog rate for 150k prompt is lower than the
        // tiered one; compare against the resolved heuristic to sanity-check the
        // tier actually changed the unit rate rather than zeroing it out.
        let rates = pricing::resolve_rates(
            &Default::default(), &Default::default(), None,
            AgentKind::ClaudeCode, Some("anthropic"), "claude-haiku-5-5", false,
            PriceRegion::International, 150_001,
        );
        let plain = pricing::resolve_rates(
            &Default::default(), &Default::default(), None,
            AgentKind::ClaudeCode, Some("anthropic"), "claude-haiku-5-5", false,
            PriceRegion::International, 0,
        );
        assert!(rates.input != plain.input || rates.output != plain.output);
    }

    #[test]
    fn local_date_derivation() {
        let now = Utc::now().timestamp_millis();
        assert_eq!(store::local_date_str(now).len(), 10);
        assert_eq!(DateTime::<Utc>::from_timestamp_millis(0).unwrap().timestamp_millis(), 0);
        let _ = Local::now().format("%Y-%m-%d").to_string();
    }
}
