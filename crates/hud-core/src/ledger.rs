use crate::agents::{registry, types::UsageDelta};
use crate::agents::eco::plans_relays::RelayReadings;
use crate::protocol::{
    AgentKind, DailyUsageBucket, UsageBreakdownItem, UsageRecord, UsageSummary,
};
use chrono::{DateTime, Duration, Local, Utc};
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

mod list_prices;

const RETENTION_DAYS: i64 = 30;

pub use crate::agents::registry::model_rate_per_1m;

pub(crate) struct SubscriptionValue {
    pub usd: f64,
    pub partial: bool,
}

pub fn estimate_cost_usd(
    model: &str, input_tokens: u64, output_tokens: u64, cache_read_tokens: u64, cache_write_tokens: u64,
) -> f64 {
    estimate_cost_usd_detailed(model, input_tokens, output_tokens, 0, cache_read_tokens, cache_write_tokens, false)
}

pub fn estimate_cost_usd_detailed(
    model: &str, input_tokens: u64, output_tokens: u64, reasoning_tokens: u64,
    cache_read_tokens: u64, cache_write_tokens: u64, is_local_free: bool,
) -> f64 {
    if is_local_free {
        return 0.0;
    }
    let (in_rate, out_rate) = model_rate_per_1m(model);
    let in_cost = (input_tokens as f64 / 1_000_000.0) * in_rate;
    let out_cost = ((output_tokens + reasoning_tokens) as f64 / 1_000_000.0) * out_rate;
    let cache_read_cost = (cache_read_tokens as f64 / 1_000_000.0) * (in_rate * 0.10);
    let cache_write_cost = (cache_write_tokens as f64 / 1_000_000.0) * (in_rate * 1.25);
    in_cost + out_cost + cache_read_cost + cache_write_cost
}

pub struct UsageLedger {
    path: Option<PathBuf>,
    records: Vec<UsageRecord>,
    seen_keys: HashSet<String>,
}

impl UsageLedger {
    pub fn load(path: Option<PathBuf>) -> Self {
        let mut records = Vec::new();
        let mut seen_keys = HashSet::new();
        let cutoff_ms = Utc::now().timestamp_millis() - RETENTION_DAYS * 86_400_000;
        if let Some(ref p) = path {
            if let Ok(file) = File::open(p) {
                for line in BufReader::new(file).lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    if trimmed.is_empty() { continue; }
                    if let Ok(rec) = serde_json::from_str::<UsageRecord>(trimmed) {
                        if rec.timestamp_ms >= cutoff_ms && seen_keys.insert(rec.event_key.clone()) {
                            records.push(rec);
                        }
                    }
                }
            }
        }
        Self { path, records, seen_keys }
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
        self.record_detailed(
            d.event_key, d.timestamp_ms, d.agent, d.session_id, d.project, d.model,
            d.input_tokens, d.output_tokens, d.reasoning_tokens, d.cache_read_tokens,
            d.cache_write_tokens, d.model_provider, d.is_local_free, d.duration_ms,
            d.context_window, d.compacted,
        )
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
        if !self.seen_keys.insert(event_key.clone()) {
            return false;
        }
        let cutoff_ms = Utc::now().timestamp_millis() - RETENTION_DAYS * 86_400_000;
        if timestamp_ms < cutoff_ms {
            return false;
        }
        let date = DateTime::<Utc>::from_timestamp_millis(timestamp_ms)
            .map(|dt| dt.with_timezone(&Local).format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| Local::now().format("%Y-%m-%d").to_string());
        let cost_usd = estimate_cost_usd_detailed(
            &model, input_tokens, output_tokens, reasoning_tokens,
            cache_read_tokens, cache_write_tokens, is_local_free,
        );
        let rec = UsageRecord {
            id: Uuid::new_v4().to_string(), event_key, timestamp_ms, date, agent, session_id,
            project: if project.trim().is_empty() { "未知项目".into() } else { project },
            model: if model.trim().is_empty() { registry::descriptor(agent).default_model.into() } else { model },
            input_tokens, output_tokens, reasoning_tokens, cache_read_tokens, cache_write_tokens,
            cost_usd, model_provider, is_local_free, duration_ms, context_window, compacted,
        };
        if let Some(ref p) = self.path {
            let _ = append_jsonl(p, &rec);
        }
        self.records.push(rec);
        self.prune_old();
        true
    }

    fn prune_old(&mut self) {
        let cutoff_ms = Utc::now().timestamp_millis() - RETENTION_DAYS * 86_400_000;
        self.records.retain(|r| r.timestamp_ms >= cutoff_ms);
    }

    pub fn clear(&mut self) {
        self.records.clear();
        self.seen_keys.clear();
        if let Some(ref p) = self.path {
            if let Some(parent) = p.parent() { let _ = std::fs::create_dir_all(parent); }
            let _ = std::fs::write(p, "");
        }
    }

    pub(crate) fn subscription_value(&self, agent: AgentKind, now_ms: i64) -> SubscriptionValue {
        use AgentKind::*;
        let routes: &[&str] = match agent {
            ClaudeCode => &["anthropic"],
            Codex => &["openai"],
            Antigravity => &["google", "antigravity"],
            Copilot => &["github"],
            GrokBot => &["xai"],
            Cursor => &["anthropic", "openai", "google", "xai", "cursor"],
            _ => &[],
        };
        let cutoff = now_ms - RETENTION_DAYS * 86_400_000;
        let mut first = now_ms;
        let mut unknown = false;
        let mut usd = 0.0;
        for record in self.records.iter().filter(|record| {
            record.agent == agent && (cutoff..=now_ms).contains(&record.timestamp_ms)
                && !record.is_local_free && !record.event_key.starts_with("sim:")
        }) {
            let Some(route) = record.model_provider.as_deref() else {
                unknown = true;
                continue;
            };
            if !routes.iter().any(|known| route.eq_ignore_ascii_case(known)) {
                continue;
            }
            let Some(price) = list_prices::observed_call_price(record) else {
                unknown = true;
                continue;
            };
            first = first.min(record.timestamp_ms);
            usd += price;
        }
        // A recent first record gives a lower bound for a partial history.
        SubscriptionValue { usd, partial: unknown || first > cutoff + 86_400_000 }
    }

    pub fn summarize(&self, daily_budget_usd: f64) -> UsageSummary {
        self.summarize_with_relays(daily_budget_usd, None)
    }

    pub(crate) fn summarize_with_relays(&self, daily_budget_usd: f64, relays: Option<&RelayReadings>) -> UsageSummary {
        let now_local = Local::now();
        let today_str = now_local.format("%Y-%m-%d").to_string();
        let now_ms = Utc::now().timestamp_millis();
        let window_5h_ms = now_ms - 5 * 3_600_000;
        let window_30d_ms = now_ms - RETENTION_DAYS * 86_400_000;

        let mut daily_map: HashMap<String, DailyUsageBucket> = HashMap::new();
        for offset in (0..30).rev() {
            let d = (now_local.date_naive() - Duration::days(offset)).format("%Y-%m-%d").to_string();
            daily_map.insert(d.clone(), DailyUsageBucket {
                date: d, total_tokens: 0, input_tokens: 0, output_tokens: 0, cache_tokens: 0, cost_usd: 0.0,
            });
        }
        let (mut today_tokens, mut today_cost_usd) = (0u64, 0.0f64);
        let (mut last_5h_tokens, mut last_5h_cost_usd) = (0u64, 0.0f64);
        let (mut last_30d_tokens, mut last_30d_cost_usd) = (0u64, 0.0f64);
        let (mut by_agent_map, mut by_model_map, mut by_project_map) = (HashMap::new(), HashMap::new(), HashMap::new());

        for rec in &self.records {
            if rec.timestamp_ms < window_30d_ms { continue; }
            let cost = cost_for_record(rec, relays);
            let cache_toks = rec.cache_read_tokens + rec.cache_write_tokens;
            let out_with_reasoning = rec.output_tokens + rec.reasoning_tokens;
            let total_toks = rec.input_tokens + out_with_reasoning + cache_toks;
            last_30d_tokens += total_toks;
            last_30d_cost_usd += cost;
            if rec.date == today_str { today_tokens += total_toks; today_cost_usd += cost; }
            if rec.timestamp_ms >= window_5h_ms { last_5h_tokens += total_toks; last_5h_cost_usd += cost; }
            if let Some(bucket) = daily_map.get_mut(&rec.date) {
                bucket.total_tokens += total_toks;
                bucket.input_tokens += rec.input_tokens;
                bucket.output_tokens += out_with_reasoning;
                bucket.cache_tokens += cache_toks;
                bucket.cost_usd += cost;
            }
            accumulate(&mut by_agent_map, rec.agent.label().to_string(), total_toks, cost);
            accumulate(&mut by_model_map, rec.model.clone(), total_toks, cost);
            accumulate(&mut by_project_map, rec.project.clone(), total_toks, cost);
        }

        let mut daily: Vec<DailyUsageBucket> = daily_map.into_values().collect();
        daily.sort_by(|a, b| a.date.cmp(&b.date));
        let safe_budget = daily_budget_usd.max(0.01);
        UsageSummary {
            today_tokens, today_cost_usd, last_5h_tokens, last_5h_cost_usd,
            last_30d_tokens, last_30d_cost_usd, daily_budget_usd: safe_budget,
            budget_ratio: today_cost_usd / safe_budget, daily,
            by_agent: sort_breakdown(by_agent_map),
            by_model: sort_breakdown(by_model_map),
            by_project: sort_breakdown(by_project_map),
        }
    }

    pub fn export_csv(&self) -> String {
        self.export_csv_with_relays(None)
    }

    pub(crate) fn export_csv_with_relays(&self, relays: Option<&RelayReadings>) -> String {
        let mut out = String::from(
            "date,timestamp_ms,agent,session_id,project,model,input_tokens,output_tokens,reasoning_tokens,cache_read_tokens,cache_write_tokens,cost_usd,model_provider,is_local_free,duration_ms,context_window,compacted\n",
        );
        for rec in &self.records {
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{},{},{:.6},{},{},{},{},{}\n",
                csv_escape(&rec.date), rec.timestamp_ms, csv_escape(rec.agent.cli_arg()),
                csv_escape(&rec.session_id), csv_escape(&rec.project), csv_escape(&rec.model),
                rec.input_tokens, rec.output_tokens, rec.reasoning_tokens, rec.cache_read_tokens,
                rec.cache_write_tokens, cost_for_record(rec, relays), csv_escape(rec.model_provider.as_deref().unwrap_or("")),
                rec.is_local_free, rec.duration_ms.map(|v| v.to_string()).unwrap_or_default(),
                rec.context_window.map(|v| v.to_string()).unwrap_or_default(), rec.compacted,
            ));
        }
        out
    }
}

fn cost_for_record(record: &UsageRecord, relays: Option<&RelayReadings>) -> f64 {
    if record.is_local_free { return 0.0; }
    let rate = relays.and_then(|relays| relays.rate(record.agent, record.model_provider.as_deref()?, &record.model));
    let Some([input, output, cache_read, cache_write]) = rate else { return record.cost_usd };
    (record.input_tokens as f64 * input
        + (record.output_tokens as f64 + record.reasoning_tokens as f64) * output
        + record.cache_read_tokens as f64 * cache_read
        + record.cache_write_tokens as f64 * cache_write) / 1_000_000.0
}

fn accumulate(map: &mut HashMap<String, UsageBreakdownItem>, key: String, tokens: u64, cost: f64) {
    let entry = map.entry(key.clone()).or_insert(UsageBreakdownItem { key, total_tokens: 0, cost_usd: 0.0, events_count: 0 });
    entry.total_tokens += tokens;
    entry.cost_usd += cost;
    entry.events_count += 1;
}

fn sort_breakdown(map: HashMap<String, UsageBreakdownItem>) -> Vec<UsageBreakdownItem> {
    let mut list: Vec<UsageBreakdownItem> = map.into_values().collect();
    list.sort_by(|a, b| {
        b.cost_usd.partial_cmp(&a.cost_usd).unwrap_or(std::cmp::Ordering::Equal).then_with(|| b.total_tokens.cmp(&a.total_tokens))
    });
    list
}

fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

fn append_jsonl(path: &Path, rec: &UsageRecord) -> std::io::Result<()> {
    if let Some(parent) = path.parent() { std::fs::create_dir_all(parent)?; }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{}", serde_json::to_string(rec)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn pricing_reasoning_local_free_and_deduplication() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("ledger.jsonl");
        let mut ledger = UsageLedger::load(Some(path.clone()));
        let now = Utc::now().timestamp_millis();

        assert!(ledger.record_detailed(
            "evt-1".into(), now, AgentKind::ClaudeCode, "s1".into(), "Agent HUD".into(),
            "claude-sonnet-4".into(), 100_000, 20_000, 10_000, 50_000, 0,
            Some("anthropic".into()), false, Some(2400), Some(200_000), false,
        ));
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
        assert_eq!(summary.today_tokens, 240_000);
        let expected = estimate_cost_usd_detailed("claude-sonnet-4", 100_000, 20_000, 10_000, 50_000, 0, false);
        assert!((summary.today_cost_usd - expected).abs() < 1e-9);
        assert!(ledger.export_csv().contains("ollama,true"));
        assert_eq!(UsageLedger::load(Some(path)).summarize(10.0).last_30d_tokens, 240_000);
    }
}
