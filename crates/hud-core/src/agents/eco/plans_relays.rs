mod config;
mod discovery;
mod prices;
mod probe;

#[cfg(test)]
pub(super) fn discover_relay_from_claude_settings(
    path: &std::path::Path,
) -> Option<discovery::Target> {
    discovery::claude_target(path)
}

use crate::agents::common::is_local_provider_url;
use crate::agents::types::{AccountQuotaView, ScanContext};
use crate::protocol::AgentKind;
pub use config::{
    normalize_manual_relay_host, validate_relay_settings, CustomRelay, ManualRelay, RelayKind,
    RelaySettings,
};
use discovery::Target;
use prices::RelayPrices;
use probe::probe;
#[cfg(test)]
pub(crate) use probe::{parse_new_api_balance, parse_openrouter_credits, parse_sub2api_usage};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;

const OFFICIAL_HOSTS: &[&str] = &[
    "api.anthropic.com",
    "api.openai.com",
    "generativelanguage.googleapis.com",
    "api.x.ai",
    "api.z.ai",
    "open.bigmodel.cn",
    "api.kimi.com",
    "api.kimi.ai",
    "api.moonshot.cn",
    "api.moonshot.ai",
    "api.deepseek.com",
    "api.minimax.io",
    "api.minimaxi.com",
    "api.minimax.cn",
    "ark.cn-beijing.volces.com",
    "dashscope.aliyuncs.com",
    "dashscope-intl.aliyuncs.com",
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Route {
    agent: AgentKind,
    name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelayView {
    pub host: String,
    pub agents: Vec<AgentKind>,
    pub detected_kind: Option<RelayKind>,
    pub has_key: bool,
    pub group_ratio: Option<f64>,
    pub priced_models: usize,
    #[serde(default)]
    pub manual: bool,
}

#[derive(Debug, Default)]
pub(crate) struct RelayReadings {
    pub(crate) views: Vec<RelayView>,
    pub(crate) accounts: Vec<AccountQuotaView>,
    prices: Vec<(Vec<Route>, RelayPrices)>,
    /// Set whenever readings are replaced; feeds query-cache fingerprints.
    pub(crate) updated_at_ms: i64,
}

impl RelayReadings {
    pub(crate) fn rate(&self, agent: AgentKind, provider: &str, model: &str) -> Option<[f64; 4]> {
        let mut matches = self.prices.iter().filter(|(routes, _)| {
            routes
                .iter()
                .any(|route| route.agent == agent && route.name.eq_ignore_ascii_case(provider))
        });
        let (_, prices) = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        prices.rate(model)
    }
}

/// Show a saved relay immediately while its network reading is pending.
pub(crate) fn project_manual_relays(
    views: &mut Vec<RelayView>,
    entries: &BTreeMap<String, ManualRelay>,
) {
    views.retain(|view| !view.manual || entries.contains_key(&view.host));
    for host in entries.keys() {
        if let Some(view) = views.iter_mut().find(|view| view.host == *host) {
            view.manual = true;
            view.has_key = true;
        } else {
            views.push(RelayView {
                host: host.clone(),
                agents: Vec::new(),
                detected_kind: None,
                has_key: true,
                group_ratio: None,
                priced_models: 0,
                manual: true,
            });
        }
    }
    views.sort_by(|a, b| a.host.cmp(&b.host));
}

pub(crate) fn poll(
    ctx: &ScanContext,
    configured: &BTreeMap<String, RelaySettings>,
    manual: &BTreeMap<String, ManualRelay>,
) -> RelayReadings {
    let mut targets: BTreeMap<_, _> = discovery::discover(ctx).into_iter()
        .map(|target| (target.host.clone(), target)).collect();
    for (host, entry) in manual {
        let target = targets.entry(host.to_owned()).or_insert_with(|| Target {
            host: host.to_owned(),
            origin: format!("https://{host}"),
            api_key: None,
            routes: Vec::new(),
        });
        target.api_key = Some(entry.api_key.clone());
    }
    let mut result = RelayReadings::default();
    let client = Client::builder()
        .timeout(Duration::from_secs(6))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok();
    for target in targets.into_values() {
        let mut agents = Vec::new();
        for route in &target.routes {
            if !agents.contains(&route.agent) {
                agents.push(route.agent);
            }
        }
        let mut view = RelayView {
            host: target.host.clone(),
            agents,
            has_key: target.api_key.is_some(),
            detected_kind: None,
            group_ratio: None,
            priced_models: 0,
            manual: manual.contains_key(&target.host),
        };
        if let (Some(settings), Some(client), Some(key)) = (
            manual.get(&target.host).map(|entry| &entry.settings)
                .or_else(|| configured.get(&target.host))
                .filter(|settings| settings.enabled),
            client.as_ref(),
            target.api_key.as_deref(),
        ) {
            let (kind, account, relay_prices) = probe(client, &target, key, settings, ctx.now_ms);
            view.detected_kind = kind;
            result.accounts.push(account);
            if let Some(prices) = relay_prices {
                view.group_ratio = Some(prices.group_ratio);
                view.priced_models = prices.count();
                if !target.routes.is_empty() {
                    result.prices.push((target.routes, prices));
                }
            }
        }
        result.views.push(view);
    }
    result
}

pub(crate) fn relay_origin(base_url: &str) -> Option<(String, String)> {
    let parsed = url::Url::parse(base_url.trim()).ok()?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    if OFFICIAL_HOSTS.contains(&host.as_str()) || is_local_provider_url(&host) {
        return None;
    }
    let origin = parsed.origin().ascii_serialization();
    Some((origin.strip_prefix("https://")?.to_owned(), origin))
}
