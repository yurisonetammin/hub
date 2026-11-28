//! International API list prices from AgentHub's Apache-2.0 price catalog at 0cbe26e2.
//! See price-catalog.LICENSE beside the imported rate snapshot.
use crate::protocol::UsageRecord;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct Catalog {
    models: HashMap<String, Model>,
    aliases: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Model {
    prices: Prices,
}

#[derive(Deserialize)]
struct Prices {
    international: Option<Price>,
}

#[derive(Deserialize)]
struct Price {
    rates: Rates,
    tiers: Vec<Tier>,
}

#[derive(Deserialize)]
struct Tier {
    from: u64,
    rates: Rates,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rates {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
}

pub(super) fn observed_call_price(record: &UsageRecord) -> Option<f64> {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    let catalog = CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("price-catalog.json")).expect("static price catalog")
    });
    let raw = record.model.to_ascii_lowercase();
    let raw = raw.strip_suffix("[1m]").unwrap_or(&raw);
    let name = catalog.aliases.get(raw).map_or(raw, String::as_str);
    let model = catalog.models.get(name).or_else(|| {
        let name = strip_date_suffix(name)?;
        catalog
            .models
            .get(catalog.aliases.get(name).map_or(name, String::as_str))
    })?;
    let price = model.prices.international.as_ref()?;
    let prompt = record
        .input_tokens
        .saturating_add(record.cache_read_tokens)
        .saturating_add(record.cache_write_tokens);
    let rates = price
        .tiers
        .iter()
        .rev()
        .find(|tier| prompt >= tier.from)
        .map_or(&price.rates, |tier| &tier.rates);
    const PICOS_PER_DOLLAR: f64 = 1_000_000_000_000.0;
    let amount = record.input_tokens as f64 * rates.input as f64
        + (record.output_tokens as f64 + record.reasoning_tokens as f64) * rates.output as f64
        + record.cache_read_tokens as f64 * rates.cache_read as f64
        + record.cache_write_tokens as f64 * rates.cache_write as f64;
    Some(amount / PICOS_PER_DOLLAR)
}

/// Strips a `-YYYYMMDD` or `-YYYY-MM-DD` suffix from a normalized model name.
pub(crate) fn strip_date_suffix(model: &str) -> Option<&str> {
    let compact = model.len().checked_sub(9).and_then(|start| {
        let tail = model.get(start..)?.strip_prefix('-')?;
        tail.bytes()
            .all(|character| character.is_ascii_digit())
            .then(|| model.get(..start))
            .flatten()
    });
    compact.or_else(|| {
        let start = model.len().checked_sub(11)?;
        let tail = model.get(start..)?.strip_prefix('-')?;
        chrono::NaiveDate::parse_from_str(tail, "%Y-%m-%d").ok()?;
        model.get(..start)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn international_list_prices_use_the_prompt_tier_and_reject_unknown_models() {
        let mut record: UsageRecord = serde_json::from_value(serde_json::json!({
            "id": "r", "event_key": "r", "timestamp_ms": 1, "date": "2026-11-27",
            "agent": "codex", "session_id": "s", "project": "p", "model": "gpt-5.4-2026-03-05",
            "input_tokens": 300_000, "output_tokens": 1000, "cache_read_tokens": 0,
            "cache_write_tokens": 0, "cost_usd": 0.0
        }))
        .unwrap();
        assert_eq!(observed_call_price(&record), Some(1.5225));
        record.model = "gpt-5.unknown".into();
        assert_eq!(observed_call_price(&record), None);
    }
}
