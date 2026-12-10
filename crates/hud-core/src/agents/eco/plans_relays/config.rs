use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayKind {
    #[default]
    Auto,
    OpenRouter,
    NewApi,
    Sub2Api,
    Custom,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RelaySettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub kind: RelayKind,
    #[serde(default)]
    pub custom: Option<CustomRelay>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_order: Option<u16>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct ManualRelay {
    pub settings: RelaySettings,
    pub api_key: String,
}

impl ManualRelay {
    pub fn is_valid(&self, host: &str) -> bool {
        validate_relay_settings(host, &self.settings)
            && !self.api_key.is_empty()
            && self.api_key.len() <= 2048
            && self.api_key.bytes().all(|byte| byte.is_ascii_graphic())
    }
}

pub fn normalize_manual_relay_host(input: &str) -> Option<String> {
    let input = input.trim();
    if input.len() > 512 { return None; }
    let url = if input.contains("://") {
        Url::parse(input).ok()?
    } else {
        Url::parse(&format!("https://{input}")).ok()?
    };
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    super::relay_origin(url.as_str()).map(|(host, _)| host)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomRelay {
    pub endpoint: String,
    pub balance_pointer: String,
    pub divisor: f64,
    pub currency: String,
    #[serde(default)]
    pub key_header: Option<String>,
}

pub fn validate_relay_settings(host: &str, settings: &RelaySettings) -> bool {
    let Some((normalized, origin)) = super::relay_origin(&format!("https://{host}")) else {
        return false;
    };
    if normalized != host {
        return false;
    }
    let text_ok = |value: Option<&str>, max| value.is_none_or(|text| {
        !text.trim().is_empty() && text.chars().count() <= max && !text.chars().any(char::is_control)
    });
    if !text_ok(settings.display_name.as_deref(), 80)
        || !text_ok(settings.display_group.as_deref(), 80)
        || !text_ok(settings.linked_account_id.as_deref(), 160)
        || settings.linked_account_id.as_deref().is_some_and(|id| id.starts_with("relay:"))
    {
        return false;
    }
    match (settings.kind, settings.custom.as_ref()) {
        (RelayKind::Custom, Some(custom)) => custom.valid(&origin),
        (RelayKind::Custom, None) => false,
        (_, None) => true,
        (_, Some(_)) => false,
    }
}

impl CustomRelay {
    pub(super) fn request_url(&self, origin: &str) -> Option<Url> {
        let base = Url::parse(origin).ok()?;
        let url = base.join(&self.endpoint).ok()?;
        (url.origin() == base.origin()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none())
        .then_some(url)
    }

    fn valid(&self, origin: &str) -> bool {
        self.endpoint.len() <= 1024
            && self.request_url(origin).is_some()
            && self.balance_pointer.starts_with('/')
            && self.balance_pointer.len() <= 256
            && self.divisor.is_finite()
            && self.divisor > 0.0
            && matches!(self.currency.as_str(), "USD" | "CNY")
            && self.key_header.as_deref().is_none_or(|name| {
                // Header overrides select an API-key header, never HTTP routing metadata.
                let lower = name.to_ascii_lowercase();
                (lower.ends_with("api-key")
                    || lower.ends_with("access-token")
                    || lower == "authorization")
                    && reqwest::header::HeaderName::from_bytes(name.as_bytes()).is_ok()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_requests_stay_on_the_exact_https_origin() {
        let config = |endpoint: &str| CustomRelay {
            endpoint: endpoint.to_owned(),
            balance_pointer: "/data/balance".into(),
            divisor: 1.0,
            currency: "USD".into(),
            key_header: None,
        };
        let origin = "https://relay.example:8443";
        assert!(config("/credits").valid(origin));
        assert!(!config("//other.example/credits").valid(origin));
        assert!(!config("https://relay.example/credits").valid(origin));
        assert!(!config("https://user@relay.example:8443/credits").valid(origin));
        assert!(!config("http://relay.example:8443/credits").valid(origin));
    }

    #[test]
    fn manual_hosts_use_a_single_https_origin() {
        assert_eq!(normalize_manual_relay_host(" https://ExAmple.COM:8443/ ").as_deref(), Some("example.com:8443"));
        assert_eq!(normalize_manual_relay_host("EXAMPLE.com").as_deref(), Some("example.com"));
        for value in ["http://example.com", "example.com/api", "example.com?query", "https://name@example.com", "localhost"] {
            assert_eq!(normalize_manual_relay_host(value), None, "{value}");
        }
    }
}
