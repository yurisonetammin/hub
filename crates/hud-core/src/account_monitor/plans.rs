use super::{history_key, window_duration, WindowHistory, DAY};
use crate::agents::types::AccountQuotaView;
use crate::ledger::UsageLedger;
use crate::protocol::AgentKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

struct Tier {
    name: &'static str,
    monthly_usd: f64,
    multiple: Option<f64>,
    short_multiple: Option<f64>,
    spellings: &'static [&'static str],
}

impl Tier {
    fn allowance(&self, span: i64) -> Option<f64> {
        if span < DAY {
            self.short_multiple.or(self.multiple)
        } else {
            self.multiple
        }
    }
}

// Monthly US list prices and allowances from the reference's November 2026 catalog.
const fn tier(
    name: &'static str,
    monthly_usd: f64,
    multiple: Option<f64>,
    spellings: &'static [&'static str],
) -> Tier {
    Tier {
        name,
        monthly_usd,
        multiple,
        short_multiple: None,
        spellings,
    }
}

fn catalog(agent: AgentKind) -> &'static [Tier] {
    match agent {
        AgentKind::ClaudeCode => {
            const {
                &[
                    tier("Pro", 20.0, Some(1.0), &["pro"]),
                    tier("Max", 100.0, Some(5.0), &["max5x"]),
                    Tier {
                        short_multiple: Some(20.0),
                        ..tier("Ultra", 200.0, Some(10.0), &["max20x", "ultra"])
                    },
                ]
            }
        }
        AgentKind::Codex => {
            const {
                &[
                    tier("Plus", 20.0, Some(1.0), &["plus"]),
                    tier(
                        "Pro 10x",
                        100.0,
                        Some(10.0),
                        &["prolite", "pro5x", "pro10x"],
                    ),
                    tier("Pro 20x", 200.0, Some(20.0), &["pro", "pro20x"]),
                ]
            }
        }
        AgentKind::Cursor => {
            const {
                &[
                    tier("Pro", 20.0, Some(1.0), &["pro"]),
                    tier("Pro+", 60.0, Some(3.0), &["pro+", "proplus"]),
                    tier("Ultra", 200.0, Some(20.0), &["ultra"]),
                ]
            }
        }
        AgentKind::Antigravity => {
            const {
                &[
                    tier("Google AI Plus", 4.99, None, &["googleaiplus", "plus"]),
                    tier("Google AI Pro", 19.99, Some(1.0), &["googleaipro", "pro"]),
                    tier(
                        "Google AI Ultra 5x",
                        99.99,
                        Some(5.0),
                        &["googleaiultra5x", "ultra5x"],
                    ),
                    tier(
                        "Google AI Ultra 20x",
                        199.99,
                        Some(20.0),
                        &["googleaiultra20x", "ultra20x"],
                    ),
                ]
            }
        }
        AgentKind::Copilot => {
            const {
                &[
                    tier("Pro", 10.0, Some(1.0), &["pro"]),
                    tier("Pro+", 39.0, Some(5.0), &["pro+", "proplus"]),
                ]
            }
        }
        AgentKind::GrokBot => {
            const {
                &[
                    tier("SuperGrok", 30.0, None, &["supergrok"]),
                    tier("SuperGrok Heavy", 300.0, None, &["supergrokheavy"]),
                ]
            }
        }
        _ => &[],
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanValue {
    pub tier: String,
    pub monthly_usd: f64,
    pub api_value_usd: f64,
    pub value_multiple: f64,
    pub partial: bool,
    pub advice: Option<PlanAdvice>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanAdvice {
    pub upgrade: bool,
    pub tier: String,
    pub monthly_usd: f64,
}

pub(super) fn plan_value(
    account: &AccountQuotaView,
    ledger: &UsageLedger,
    history: &BTreeMap<String, WindowHistory>,
    now: i64,
) -> Option<PlanValue> {
    let normalized: String = account
        .plan
        .as_deref()?
        .to_ascii_lowercase()
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || *character == '+')
        .collect();
    let tiers = catalog(account.agent);
    let tier = tiers
        .iter()
        .find(|tier| tier.spellings.contains(&normalized.as_str()))?;
    let value = ledger.subscription_value(account.agent, now);
    let advice = recommend(account, tiers, tier, history).map(|target| PlanAdvice {
        upgrade: target.monthly_usd > tier.monthly_usd,
        tier: target.name.to_owned(),
        monthly_usd: target.monthly_usd,
    });
    Some(PlanValue {
        tier: tier.name.to_owned(),
        monthly_usd: tier.monthly_usd,
        api_value_usd: value.usd,
        value_multiple: value.usd / tier.monthly_usd,
        partial: value.partial,
        advice,
    })
}

fn recommend<'a>(
    account: &AccountQuotaView,
    tiers: &'a [Tier],
    tier: &Tier,
    history: &BTreeMap<String, WindowHistory>,
) -> Option<&'a Tier> {
    tier.multiple?;
    let mut windows = Vec::new();
    let mut full_coverage = true;
    for window in &account.windows {
        let Some(duration) = window_duration(account.agent, &window.label) else {
            full_coverage = false;
            continue;
        };
        let cycles = history
            .get(&history_key(&account.id, &window.label))
            .into_iter()
            .flat_map(|history| &history.previous_cycles)
            .filter(|cycle| cycle.plan == account.plan && cycle.duration_ms == Some(duration))
            .collect::<Vec<_>>();
        if cycles.len() < 2 || cycles.iter().any(|cycle| !cycle.near_reset) {
            full_coverage = false;
        }
        let max = cycles
            .iter()
            .fold(0.0_f64, |peak, cycle| peak.max(cycle.peak_pct));
        let saturated = cycles.iter().filter(|cycle| cycle.peak_pct >= 95.0).count() >= 2;
        windows.push((duration, max, saturated));
    }
    let longest = windows.iter().map(|(span, _, _)| *span).max()?;
    if longest < DAY {
        return None;
    }
    let saturated = windows
        .iter()
        .any(|(span, _, at_limit)| *span == longest && *at_limit);
    let fits = |candidate: &Tier| {
        windows.iter().all(|(span, peak, _)| {
            tier.allowance(*span)
                .zip(candidate.allowance(*span))
                .is_some_and(|(current, other)| peak * current / other <= 80.0)
        })
    };
    if saturated {
        tiers
            .iter()
            .find(|candidate| candidate.monthly_usd > tier.monthly_usd && fits(candidate))
    } else if full_coverage {
        tiers
            .iter()
            .find(|candidate| candidate.monthly_usd < tier.monthly_usd && fits(candidate))
    } else {
        None
    }
}
