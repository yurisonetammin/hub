use super::{prices, validate_relay_settings, RelayKind, RelayPrices, RelaySettings, Target};
use crate::agents::types::{AccountQuotaView, QuotaStatus};
use crate::protocol::AgentKind;
use reqwest::blocking::Client;
use serde_json::Value;

pub(super) fn probe(
    client: &Client,
    target: &Target,
    key: &str,
    settings: &RelaySettings,
    now_ms: i64,
) -> (Option<RelayKind>, AccountQuotaView, Option<RelayPrices>) {
    let agent = target.routes.first().map_or(AgentKind::Codex, |route| route.agent);
    let kind = match (settings.kind, target.host.as_str()) {
        (RelayKind::Auto, "openrouter.ai") => RelayKind::OpenRouter,
        (kind, _) => kind,
    };

    let ask = |path: &str| {
        fetch(
            client
                .get(format!("{}{path}", target.origin))
                .bearer_auth(key),
        )
    };
    let public = |path: &str| fetch(client.get(format!("{}{path}", target.origin)));

    let mut authentication_failed = false;
    let mut account = None;
    let mut picked = None;
    let mut relay_prices = None;

    if kind == RelayKind::OpenRouter {
        picked = Some(kind);
        for path in ["/api/v1/credits", "/api/v1/key"] {
            match ask(path) {
                Ok(body) if path == "/api/v1/credits" => {
                    account = parse_openrouter_credits(&body, agent, now_ms);
                }
                Ok(body) => {
                    if let Some(amount) = body.pointer("/data/limit_remaining").and_then(number) {
                        account = Some(relay_account(target, "OpenRouter", now_ms, amount, "USD"));
                    }
                }
                Err(status) => authentication_failed |= matches!(status, 401 | 403),
            }
            if account.is_some() {
                break;
            }
        }
    } else if matches!(kind, RelayKind::NewApi | RelayKind::Auto) {
        let status = public("/api/status").unwrap_or_default();
        let status_data = status.get("data").unwrap_or(&status);
        let is_new_api = status_data["quota_per_unit"]
            .as_f64()
            .is_some_and(|unit| unit > 0.0);
        if is_new_api || kind == RelayKind::NewApi {
            picked = Some(RelayKind::NewApi);
            let token = ask("/api/usage/token/");
            match &token {
                Ok(body) => {
                    account = parse_new_api_balance(status_data, body, &target.host, agent, now_ms)
                }
                Err(status) => authentication_failed |= matches!(status, 401 | 403),
            }
            if let Ok(price_list) = public("/api/pricing") {
                relay_prices = prices::parse(&price_list, &token.unwrap_or_default());
            }
        }
    }

    if kind == RelayKind::Sub2Api || (kind == RelayKind::Auto && picked.is_none()) {
        match ask("/v1/usage") {
            Ok(body) => {
                account = parse_sub2api_usage(&body, &target.host, agent, now_ms);
                if account.is_some() {
                    picked = Some(RelayKind::Sub2Api);
                }
            }
            Err(status) => authentication_failed |= matches!(status, 401 | 403),
        }
        if kind == RelayKind::Sub2Api {
            picked = Some(kind);
        }
    }

    if kind == RelayKind::Custom {
        picked = Some(kind);
        if let Some(custom) = settings
            .custom
            .as_ref()
            .filter(|_| validate_relay_settings(&target.host, settings))
        {
            if let Some(url) = custom.request_url(&target.origin) {
                let request = client.get(url);
                let request = match custom.key_header.as_deref() {
                    Some(name) if !name.eq_ignore_ascii_case("authorization") => {
                        request.header(name, key)
                    }
                    _ => request.bearer_auth(key),
                };
                match fetch(request) {
                    Ok(body) => {
                        if let Some(amount) = body
                            .pointer(&custom.balance_pointer)
                            .and_then(number)
                            .map(|amount| amount / custom.divisor)
                            .filter(|amount| amount.is_finite())
                        {
                            account = Some(relay_account(
                                target,
                                "Custom",
                                now_ms,
                                amount,
                                &custom.currency,
                            ));
                        }
                    }
                    Err(status) => authentication_failed |= matches!(status, 401 | 403),
                }
            }
        }
    }

    let mut account = account.unwrap_or_else(|| {
        let mut account = relay_account(target, "Relay", now_ms, 0.0, "USD");
        account.balance = None;
        account.balance_currency = None;
        account.status = if authentication_failed {
            QuotaStatus::AuthRequired
        } else {
            QuotaStatus::Unavailable
        };
        account.note = Some(if authentication_failed {
            "Relay rejected the configured credential."
        } else if picked.is_none() {
            "Relay type could not be detected. Choose a template or configure a custom endpoint."
        } else {
            "The relay did not provide a readable balance."
        }.into());
        account
    });
    account.id = format!("relay:{}", target.host);
    account.account_label = Some(target.host.clone());
    (picked, account, relay_prices)
}

fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
}

fn fetch(request: reqwest::blocking::RequestBuilder) -> Result<Value, u16> {
    use std::io::Read;
    let response = request.send().map_err(|_| 0u16)?;
    if !response.status().is_success() {
        return Err(response.status().as_u16());
    }
    let mut data = Vec::new();
    response
        .take(2_000_001)
        .read_to_end(&mut data)
        .map_err(|_| 0u16)?;
    if data.len() > 2_000_000 {
        return Err(0);
    }
    serde_json::from_slice(&data).map_err(|_| 0)
}

fn relay_account(
    target: &Target,
    plan: &str,
    now_ms: i64,
    amount: f64,
    currency: &str,
) -> AccountQuotaView {
    AccountQuotaView {
        id: format!("relay:{}", target.host),
        agent: target.routes[0].agent,
        provider: target.host.clone(),
        account_label: Some(target.host.clone()),
        plan: Some(plan.into()),
        status: QuotaStatus::Ok,
        windows: Vec::new(),
        balance: Some(amount),
        balance_currency: Some(currency.into()),
        note: None,
        updated_at_ms: now_ms, reset_credits: None,
    }
}

pub(crate) fn parse_openrouter_credits(
    body: &Value,
    agent: AgentKind,
    now_ms: i64,
) -> Option<AccountQuotaView> {
    let data = body.get("data").unwrap_or(body);
    let total = data["total_credits"].as_f64()?;
    let remaining = (total - data["total_usage"].as_f64().unwrap_or(0.0)).max(0.0);
    Some(AccountQuotaView {
        id: "relay:openrouter.ai".into(),
        agent,
        provider: "OpenRouter".into(),
        account_label: Some("openrouter.ai".into()),
        plan: Some("Relay Credits".into()),
        status: QuotaStatus::Ok,
        windows: Vec::new(),
        balance: Some(remaining),
        balance_currency: Some("USD".into()),
        note: None,
        updated_at_ms: now_ms, reset_credits: None,
    })
}

pub(crate) fn parse_new_api_balance(
    status_data: &Value,
    usage_json: &Value,
    host: &str,
    agent: AgentKind,
    now_ms: i64,
) -> Option<AccountQuotaView> {
    let per_unit = status_data["quota_per_unit"]
        .as_f64()
        .filter(|&v| v > 0.0)
        .unwrap_or(500_000.0);
    let data = &usage_json["data"];
    let quota = data["user_quota"]["total_available"].as_f64().or_else(|| {
        (data["unlimited_quota"] != true)
            .then(|| data["total_available"].as_f64())
            .flatten()
    })?;
    let shown = status_data["quota_display_type"]
        .as_str()
        .map(str::to_ascii_uppercase)
        .unwrap_or_else(|| {
            if status_data["display_in_currency"] == false {
                "TOKENS".into()
            } else {
                "USD".into()
            }
        });
    let (amount, currency) = match shown.as_str() {
        "CNY" => (
            quota / per_unit * status_data["usd_exchange_rate"].as_f64().unwrap_or(1.0),
            "CNY",
        ),
        "USD" => (quota / per_unit, "USD"),
        _ => return None,
    };
    let name = status_data["system_name"]
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty() && n.chars().count() <= 40)
        .unwrap_or(host);
    Some(AccountQuotaView {
        id: format!("relay:{host}"),
        agent,
        provider: name.into(),
        account_label: Some(host.into()),
        plan: Some("New-API".into()),
        status: QuotaStatus::Ok,
        windows: Vec::new(),
        balance: Some(amount),
        balance_currency: Some(currency.into()),
        note: None,
        updated_at_ms: now_ms, reset_credits: None,
    })
}

pub(crate) fn parse_sub2api_usage(
    body: &Value,
    host: &str,
    agent: AgentKind,
    now_ms: i64,
) -> Option<AccountQuotaView> {
    let amount = body["remaining"]
        .as_f64()
        .or_else(|| body["quota"]["remaining"].as_f64())
        .or_else(|| body["balance"].as_f64())?;
    let currency = body["unit"]
        .as_str()
        .or_else(|| body["quota"]["unit"].as_str())
        .unwrap_or("USD")
        .to_ascii_uppercase();
    Some(AccountQuotaView {
        id: format!("relay:{host}"),
        agent,
        provider: host.into(),
        account_label: Some(host.into()),
        plan: Some("Sub2API".into()),
        status: QuotaStatus::Ok,
        windows: Vec::new(),
        balance: Some(amount),
        balance_currency: Some(currency),
        note: None,
        updated_at_ms: now_ms, reset_credits: None,
    })
}
