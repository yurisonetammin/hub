use super::{
    csv_escape, PriceCtx, RateCache, Sums,
};
use crate::ledger::list_prices;
use crate::ledger::pricing;
use crate::ledger::store::{local_date_str, UsageStore};
use crate::protocol::{
    AgentKind, UsageRecord,
};
use std::str::FromStr;

impl UsageStore {
    // --------------------------------------------------------------------- CSV

    /// Full-ledger CSV (same columns as the legacy JSONL export).
    pub fn export_csv(&self, pricing: &PriceCtx<'_>) -> String {
        let mut out = String::from(
            "date,timestamp_ms,agent,session_id,project,model,input_tokens,output_tokens,reasoning_tokens,cache_read_tokens,cache_write_tokens,cost_usd,model_provider,is_local_free,duration_ms,context_window,compacted\n",
        );
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT date, at_ms, agent, session_id, project, model, COALESCE(provider,''),
                    is_local_free, input, output, reasoning, cache_read, cache_write,
                    duration_ms, context_window, compacted
             FROM usage_event ORDER BY at_ms ASC",
        ) else {
            return out;
        };
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, i64>(11)?,
                r.get::<_, i64>(12)?,
                r.get::<_, Option<i64>>(13)?,
                r.get::<_, Option<i64>>(14)?,
                r.get::<_, i64>(15)?,
            ))
        });
        let Ok(rows) = rows else { return out };
        let rate_cache = RateCache::new(*pricing, super::largest_contexts(&self.conn));
        for row in rows.flatten() {
            let (
                date, at_ms, agent, session_id, project, model, provider, is_local_free,
                input, output, reasoning, cache_read, cache_write, duration_ms, context_window,
                compacted,
            ) = row;
            let Ok(agent_kind) = AgentKind::from_str(&agent) else { continue };
            let mut sums = Sums::default();
            sums.add(input, output, reasoning, cache_read, cache_write);
            let rates = rate_cache.rates(&agent_kind, &provider, &model, is_local_free != 0);
            let cost = pricing::cost_usd(&rates, pricing.fx_cny_per_usd, &sums.tokens());
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{},{},{:.6},{},{},{},{},{}\n",
                csv_escape(&date),
                at_ms,
                csv_escape(agent_kind.cli_arg()),
                csv_escape(&session_id),
                csv_escape(&project),
                csv_escape(&model),
                input,
                output,
                reasoning,
                cache_read,
                cache_write,
                cost,
                csv_escape(&provider),
                is_local_free != 0,
                duration_ms.map(|v| v.to_string()).unwrap_or_default(),
                context_window.map(|v| v.to_string()).unwrap_or_default(),
                compacted != 0,
            ));
        }
        out
    }

    // ----------------------------------------------------- subscription value

    /// Subscription-equivalent spend for one agent, from international list prices.
    pub fn subscription_value(&self, agent: AgentKind, now_ms: i64) -> crate::ledger::SubscriptionValue {
        use crate::ledger::SubscriptionValue;
        use crate::protocol::AgentKind::*;
        let routes: &[&str] = match agent {
            ClaudeCode => &["anthropic"],
            Codex => &["openai"],
            Antigravity => &["google", "antigravity"],
            Copilot => &["github"],
            GrokBot => &["xai"],
            Cursor => &["anthropic", "openai", "google", "xai", "cursor"],
            _ => &[],
        };
        let cutoff = now_ms - 30 * 86_400_000;
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT at_ms, model, COALESCE(provider,''), input, output, reasoning, cache_read, cache_write, event_key
             FROM usage_event WHERE agent = ?1 AND at_ms >= ?2 AND provider IS NOT NULL AND is_local_free = 0
             ORDER BY at_ms ASC",
        ) else {
            return SubscriptionValue { usd: 0.0, partial: true };
        };
        let rows = stmt.query_map(rusqlite::params![agent.cli_arg(), cutoff], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, String>(8)?,
            ))
        });
        let Ok(rows) = rows else {
            return SubscriptionValue { usd: 0.0, partial: true };
        };
        let mut first = now_ms;
        let mut unknown = false;
        let mut usd = 0.0;
        for (at_ms, model, provider, input, output, reasoning, cache_read, cache_write, event_key) in
            rows.flatten()
        {
            if !routes.iter().any(|known| provider.eq_ignore_ascii_case(known)) {
                continue;
            }
            // Simulated rows are test fixtures, not real subscription spend.
            if event_key.starts_with("sim-") || event_key.starts_with("sim:") {
                continue;
            }
            let record = UsageRecord {
                id: String::new(),
                event_key: String::new(),
                timestamp_ms: at_ms,
                date: local_date_str(at_ms),
                agent,
                session_id: String::new(),
                project: String::new(),
                model: model.clone(),
                input_tokens: input.max(0) as u64,
                output_tokens: output.max(0) as u64,
                reasoning_tokens: reasoning.max(0) as u64,
                cache_read_tokens: cache_read.max(0) as u64,
                cache_write_tokens: cache_write.max(0) as u64,
                cost_usd: 0.0,
                model_provider: Some(provider.clone()),
                is_local_free: false,
                duration_ms: None,
                context_window: None,
                compacted: false,
            };
            let Some(price) = list_prices::observed_call_price(&record) else {
                unknown = true;
                continue;
            };
            first = first.min(at_ms);
            usd += price;
        }
        SubscriptionValue { usd, partial: unknown || first > cutoff + 86_400_000 }
    }
}
