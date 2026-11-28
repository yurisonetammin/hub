//! Price resolution for usage cost queries.
//!
//! Precedence (highest first): custom user price → local free → relay-observed
//! rate → relay multiplier × catalog → catalog (region-aware) → built-in
//! heuristic table. All rates are per 1M tokens; CNY amounts are converted to
//! USD for display via the configured FX rate. Nothing is baked into stored
//! rows, so changing any of these settings re-prices history instantly.
use super::list_prices;
use crate::agents::registry;
use crate::agents::eco::plans_relays::RelayReadings;
use crate::protocol::{AgentKind, CustomPrice, PriceCurrency, PriceOrigin, PriceRegion, TokenBreakdown};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Heuristic insert-time estimate (kept for compatibility; ledger queries use
/// the full price chain instead).
#[allow(clippy::too_many_arguments)]
pub fn estimate_cost_usd(
    model: &str, input_tokens: u64, output_tokens: u64, cache_read_tokens: u64, cache_write_tokens: u64,
) -> f64 {
    estimate_cost_usd_detailed(model, input_tokens, output_tokens, 0, cache_read_tokens, cache_write_tokens, false)
}

#[allow(clippy::too_many_arguments)]
pub fn estimate_cost_usd_detailed(
    model: &str, input_tokens: u64, output_tokens: u64, reasoning_tokens: u64,
    cache_read_tokens: u64, cache_write_tokens: u64, is_local_free: bool,
) -> f64 {
    if is_local_free {
        return 0.0;
    }
    let (in_rate, out_rate) = registry::model_rate_per_1m(model);
    let in_cost = (input_tokens as f64 / 1_000_000.0) * in_rate;
    let out_cost = ((output_tokens + reasoning_tokens) as f64 / 1_000_000.0) * out_rate;
    let cache_read_cost = (cache_read_tokens as f64 / 1_000_000.0) * (in_rate * 0.10);
    let cache_write_cost = (cache_write_tokens as f64 / 1_000_000.0) * (in_rate * 1.25);
    in_cost + out_cost + cache_read_cost + cache_write_cost
}

/// Unit rates for one model, per 1M tokens, in the model's billing currency.
#[derive(Debug, Clone, Copy)]
pub struct ResolvedRates {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub currency: PriceCurrency,
    pub origin: PriceOrigin,
}

impl ResolvedRates {
    /// Re-expresses the rates in `target` currency (for unified USD display).
    pub fn in_currency(&self, target: PriceCurrency, fx_cny_per_usd: f64) -> ResolvedRates {
        if self.currency == target || fx_cny_per_usd <= 0.0 {
            return *self;
        }
        let factor = match target {
            PriceCurrency::Usd => 1.0 / fx_cny_per_usd, // CNY → USD
            PriceCurrency::Cny => fx_cny_per_usd,       // USD → CNY
        };
        ResolvedRates {
            input: self.input * factor,
            output: self.output * factor,
            cache_read: self.cache_read * factor,
            cache_write: self.cache_write * factor,
            currency: target,
            origin: self.origin,
        }
    }
}

#[derive(Deserialize)]
struct Catalog {
    models: BTreeMap<String, CatalogModel>,
    aliases: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct CatalogModel {
    #[serde(default)]
    prices: CatalogPrices,
    #[serde(default, rename = "contextWindow")]
    context_window: Option<u64>,
}

#[derive(Deserialize, Default)]
struct CatalogPrices {
    #[serde(default)]
    international: Option<CatalogPrice>,
    #[serde(default)]
    china: Option<CatalogPrice>,
}

#[derive(Deserialize)]
struct CatalogPrice {
    rates: Rates,
    #[serde(default)]
    tiers: Vec<Tier>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rates {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
}

#[derive(Deserialize)]
struct Tier {
    from: u64,
    rates: Rates,
}

const PICOS_PER_UNIT: f64 = 1_000_000_000_000.0;

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("price-catalog.json")).expect("static price catalog")
    })
}

fn catalog_entry(model: &str) -> Option<&'static CatalogModel> {
    let raw = model.trim().to_ascii_lowercase();
    let raw = raw.strip_suffix("[1m]").unwrap_or(&raw).to_string();
    let cat = catalog();
    let name = cat.aliases.get(raw.as_str()).cloned().unwrap_or(raw.clone());
    if let Some(entry) = cat.models.get(name.as_str()) {
        return Some(entry);
    }
    let stripped = list_prices::strip_date_suffix(&name)?.to_string();
    let name = cat.aliases.get(stripped.as_str()).cloned().unwrap_or(stripped);
    cat.models.get(name.as_str())
}

/// Rates for one catalog price entry, honouring volume tiers (per 1M tokens).
fn catalog_rates(price: &CatalogPrice, prompt_tokens: u64) -> [f64; 4] {
    let rates = price
        .tiers
        .iter()
        .rev()
        .find(|tier| prompt_tokens >= tier.from)
        .map_or(&price.rates, |tier| &tier.rates);
    [
        rates.input as f64 / PICOS_PER_UNIT,
        rates.output as f64 / PICOS_PER_UNIT,
        rates.cache_read as f64 / PICOS_PER_UNIT,
        rates.cache_write as f64 / PICOS_PER_UNIT,
    ]
}

/// Context window for a model: reported value wins, then catalog, then the
/// largest prompt ever observed, then the 200K default.
pub fn context_window_for(model: &str, reported: Option<u64>, largest_seen: u64) -> u64 {
    if let Some(w) = reported.filter(|w| *w > 0) {
        return w;
    }
    if let Some(w) = catalog_entry(model).and_then(|m| m.context_window) {
        return w;
    }
    if largest_seen > 200_000 {
        return largest_seen;
    }
    200_000
}

/// Resolves unit rates for one usage row. `tier_prompt` selects the catalog's
/// long-context pricing tier (largest prompt observed for the model; volume
/// tiers like >200k only apply above their threshold).
#[allow(clippy::too_many_arguments)]
pub fn resolve_rates(
    custom_prices: &BTreeMap<String, CustomPrice>,
    relay_multipliers: &BTreeMap<String, f64>,
    relays: Option<&RelayReadings>,
    agent: AgentKind,
    provider: Option<&str>,
    model: &str,
    is_local_free: bool,
    region: PriceRegion,
    tier_prompt: u64,
) -> ResolvedRates {
    if is_local_free {
        return ResolvedRates {
            input: 0.0, output: 0.0, cache_read: 0.0, cache_write: 0.0,
            currency: PriceCurrency::Usd, origin: PriceOrigin::Local,
        };
    }

    // 1. Custom price: exact model key, or `model#provider` route-scoped key.
    let exact = model.trim().to_ascii_lowercase();
    let routed = provider.map(|p| format!("{exact}#{}", p.trim().to_ascii_lowercase()));
    for key in [routed.as_deref(), Some(exact.as_str())].into_iter().flatten() {
        if let Some((_, cp)) = custom_prices.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
            return ResolvedRates {
                input: cp.input.max(0.0),
                output: cp.output.max(0.0),
                cache_read: cp.cache_read.max(0.0),
                cache_write: cp.cache_write.max(0.0),
                currency: cp.currency,
                origin: PriceOrigin::Custom,
            };
        }
    }

    // 2. Relay-observed rates (per 1M, treated as USD).
    if let (Some(relays), Some(provider)) = (relays, provider) {
        if let Some([input, output, cache_read, cache_write]) = relays.rate(agent, provider, model) {
            return ResolvedRates {
                input, output, cache_read, cache_write,
                currency: PriceCurrency::Usd, origin: PriceOrigin::Relay,
            };
        }
    }

    // 3. Relay multiplier × catalog international rates (heuristic table as fallback).
    if let Some(provider) = provider.filter(|p| !p.trim().is_empty()) {
        if let Some(mult) = multiplier_for(relay_multipliers, provider) {
            let mult = mult.clamp(0.001, 1_000.0);
            if let Some(entry) = catalog_entry(model) {
                if let Some(intl) = entry.prices.international.as_ref() {
                    let [i, o, r, w] = catalog_rates(intl, tier_prompt);
                    return ResolvedRates {
                        input: i * mult, output: o * mult,
                        cache_read: r * mult, cache_write: w * mult,
                        currency: PriceCurrency::Usd, origin: PriceOrigin::Multiplier,
                    };
                }
            }
            let (i, o) = registry::model_rate_per_1m(model);
            let (rm, wm) = cache_multipliers(model);
            return ResolvedRates {
                input: i * mult, output: o * mult,
                cache_read: i * rm * mult, cache_write: i * wm * mult,
                currency: PriceCurrency::Usd, origin: PriceOrigin::Multiplier,
            };
        }
    }

    // 4. Catalog rates for the configured region (china falls back to international).
    if let Some(entry) = catalog_entry(model) {
        let region_price = match region {
            PriceRegion::China => entry.prices.china.as_ref(),
            PriceRegion::International => None,
        };
        if let Some(price) = region_price.or(entry.prices.international.as_ref()) {
            let currency = if region_price.is_some() { PriceCurrency::Cny } else { PriceCurrency::Usd };
            let [i, o, r, w] = catalog_rates(price, tier_prompt);
            return ResolvedRates {
                input: i, output: o, cache_read: r, cache_write: w,
                currency, origin: PriceOrigin::Catalog,
            };
        }
    }

    // 5. Built-in heuristic table with cache multipliers.
    let (i, o) = registry::model_rate_per_1m(model);
    let (rm, wm) = cache_multipliers(model);
    ResolvedRates {
        input: i, output: o, cache_read: i * rm, cache_write: i * wm,
        currency: PriceCurrency::Usd, origin: PriceOrigin::Catalog,
    }
}

/// Multiplier for a relay provider label; accepts `host` keys too.
fn multiplier_for(multipliers: &BTreeMap<String, f64>, provider: &str) -> Option<f64> {
    let trimmed = provider.trim();
    multipliers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(trimmed))
        .map(|(_, v)| *v)
        .or_else(|| {
            // Provider strings sometimes carry a URL; try the host part.
            let host = trimmed.split("://").last()?.split('/').next()?.split(':').next()?;
            multipliers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(host))
                .map(|(_, v)| *v)
        })
}

/// Cache rate multipliers applied to the input rate for models without exact
/// catalog rates. Anthropic-style 0.10/1.25 for Claude; ~0.10 read / 1.0 write
/// for DeepSeek; 0.25/1.0 elsewhere.
fn cache_multipliers(model: &str) -> (f64, f64) {
    let m = model.to_ascii_lowercase();
    if m.contains("claude") || m.contains("opus") || m.contains("sonnet") || m.contains("haiku") {
        (0.10, 1.25)
    } else if m.contains("deepseek") {
        (0.10, 1.0)
    } else {
        (0.25, 1.0)
    }
}

/// Cost in USD for one usage row at the resolved rates.
pub fn cost_usd(rates: &ResolvedRates, fx_cny_per_usd: f64, tokens: &TokenBreakdown) -> f64 {
    let usd = rates.in_currency(PriceCurrency::Usd, fx_cny_per_usd);
    (tokens.input as f64 * usd.input
        + (tokens.output + tokens.reasoning) as f64 * usd.output
        + tokens.cache_read as f64 * usd.cache_read
        + tokens.cache_write as f64 * usd.cache_write)
        / 1_000_000.0
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_rates_resolve_for_claude_with_cache_kinds() {
        let rates = resolve_rates(
            &Default::default(), &Default::default(), None,
            AgentKind::ClaudeCode, Some("anthropic"),
            "claude-sonnet-4-5", false, PriceRegion::International,
             0,
        );
        assert_eq!(rates.currency, PriceCurrency::Usd);
        assert_eq!(rates.origin, PriceOrigin::Catalog);
        assert!(rates.input > 0.0 && rates.output > rates.input);
        assert!(rates.cache_read < rates.input);
    }

    #[test]
    fn custom_price_wins_and_multiplier_scales_catalog() {
        let mut custom = BTreeMap::new();
        custom.insert("my-model".to_string(), CustomPrice {
            currency: PriceCurrency::Cny, input: 4.0, output: 14.0, cache_read: 0.8, cache_write: 4.0,
        });
        let rates = resolve_rates(
            &custom, &Default::default(), None,
            AgentKind::Glm, None, "my-model", false, PriceRegion::International, 0,
        );
        assert_eq!(rates.origin, PriceOrigin::Custom);
        assert_eq!(rates.currency, PriceCurrency::Cny);
        assert_eq!(rates.input, 4.0);

        let mut mult = BTreeMap::new();
        mult.insert("custom".to_string(), 1.5);
        let rates = resolve_rates(
            &Default::default(), &mult, None,
            AgentKind::ClaudeCode, Some("custom"), "claude-sonnet-4-5", false,
            PriceRegion::International, 0,
        );
        assert_eq!(rates.origin, PriceOrigin::Multiplier);
        let base = resolve_rates(
            &Default::default(), &Default::default(), None,
            AgentKind::ClaudeCode, Some("anthropic"), "claude-sonnet-4-5", false,
            PriceRegion::International, 0,
        );
        assert!((rates.input - base.input * 1.5).abs() < 1e-9);
    }

    #[test]
    fn local_free_is_zero_and_fx_converts() {
        let rates = resolve_rates(
            &Default::default(), &Default::default(), None,
            AgentKind::Codex, Some("ollama"), "qwen3:30b", true, PriceRegion::International, 0,
        );
        assert_eq!(rates.origin, PriceOrigin::Local);
        let tokens = TokenBreakdown { input: 1_000_000, output: 100_000, ..Default::default() };
        assert_eq!(cost_usd(&rates, 7.2, &tokens), 0.0);

        let cny = ResolvedRates {
            input: 4.0, output: 14.0, cache_read: 0.8, cache_write: 4.0,
            currency: PriceCurrency::Cny, origin: PriceOrigin::Custom,
        };
        let usd_cost = cost_usd(&cny, 8.0, &tokens);
        // (1M input at ¥4 + 100k output at ¥14) = CNY 5.4 -> USD 0.675 at 8.0.
        assert!((usd_cost - 0.675).abs() < 1e-9);
    }

    #[test]
    fn context_window_falls_back_to_catalog_then_default() {
        assert_eq!(context_window_for("unknown-thing-xyz", None, 0), 200_000);
        assert_eq!(context_window_for("unknown-thing-xyz", Some(128_000), 0), 128_000);
        // Catalog-backed window beats the 200K default.
        let catalog_window = context_window_for("claude-sonnet-4-5", None, 0);
        assert!(catalog_window >= 200_000);
        assert_eq!(
            context_window_for("claude-sonnet-4-5", Some(99_999), 0),
            99_999
        );
    }
}
