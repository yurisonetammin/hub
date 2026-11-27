use crate::agents::common::is_local_provider_url;
use serde_json::Value;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteKind {
    OfficialAnthropic,
    LocalFree,
    ThirdPartyRelay,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteInfo {
    pub base_url: Option<String>,
    pub provider: String,
    pub kind: RouteKind,
    pub is_local_free: bool,
    pub api_key: Option<String>,
}

impl Default for RouteInfo {
    fn default() -> Self {
        Self {
            base_url: None,
            provider: "anthropic".to_string(),
            kind: RouteKind::OfficialAnthropic,
            is_local_free: false,
            api_key: None,
        }
    }
}

/// Classifies an `ANTHROPIC_BASE_URL` into official Anthropic, local free server,
/// or third-party relay/coding-plan endpoint.
pub fn classify_base_url(base_url: Option<&str>, api_key: Option<String>) -> RouteInfo {
    let Some(raw) = base_url.map(str::trim).filter(|s| !s.is_empty()) else {
        return RouteInfo {
            api_key,
            ..RouteInfo::default()
        };
    };

    if is_local_provider_url(raw) {
        let provider = infer_local_provider_name(raw);
        return RouteInfo {
            base_url: Some(raw.to_string()),
            provider,
            kind: RouteKind::LocalFree,
            is_local_free: true,
            api_key,
        };
    }

    let host = url::Url::parse(raw)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .unwrap_or_else(|| raw.to_ascii_lowercase());

    if host == "api.anthropic.com" || host.ends_with(".anthropic.com") {
        return RouteInfo {
            base_url: Some(raw.to_string()),
            provider: "anthropic".to_string(),
            kind: RouteKind::OfficialAnthropic,
            is_local_free: false,
            api_key,
        };
    }

    let provider = classify_third_party_host(&host);
    RouteInfo {
        base_url: Some(raw.to_string()),
        provider,
        kind: RouteKind::ThirdPartyRelay,
        is_local_free: false,
        api_key,
    }
}

fn infer_local_provider_name(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("11434") || lower.contains("ollama") {
        "ollama".to_string()
    } else if lower.contains("1234") || lower.contains("lmstudio") || lower.contains("lm-studio") {
        "lmstudio".to_string()
    } else if lower.contains("vllm") {
        "vllm".to_string()
    } else if lower.contains("8080") || lower.contains("llama") {
        "llama.cpp".to_string()
    } else {
        "local".to_string()
    }
}

fn classify_third_party_host(host: &str) -> String {
    if host.contains("z.ai") || host.contains("bigmodel.cn") {
        "glm".to_string()
    } else if host.contains("kimi.com") || host.contains("kimi.ai") || host.contains("moonshot") {
        "kimi".to_string()
    } else if host.contains("deepseek.com") {
        "deepseek".to_string()
    } else if host.contains("minimax") || host.contains("minimaxi") {
        "minimax".to_string()
    } else if host.contains("openrouter.ai") {
        "openrouter".to_string()
    } else if host.contains("bedrock") || host.contains("amazonaws.com") {
        "aws-bedrock".to_string()
    } else if host.contains("googleapis.com") || host.contains("vertex") {
        "google-vertex".to_string()
    } else if host.contains("volces.com") || host.contains("ark.") {
        "ark".to_string()
    } else {
        host.to_string()
    }
}

/// Extracts `ANTHROPIC_BASE_URL` and auth key from a Claude `settings.json` object.
pub fn route_from_settings_value(settings: &Value) -> Option<(String, Option<String>)> {
    let env = settings.get("env")?;
    let base = env
        .get("ANTHROPIC_BASE_URL")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let key = env
        .get("ANTHROPIC_AUTH_TOKEN")
        .or_else(|| env.get("ANTHROPIC_API_KEY"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some((base, key))
}

/// Resolves the effective Claude Code API route for `config_dir` by checking
/// `settings.local.json`, `settings.json`, and process environment variables
/// (highest precedence first: process env > settings.local.json > settings.json).
pub fn detect_route(config_dir: &Path) -> RouteInfo {
    let env_base = std::env::var("ANTHROPIC_BASE_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let env_key = std::env::var("ANTHROPIC_AUTH_TOKEN")
        .or_else(|_| std::env::var("ANTHROPIC_API_KEY"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if env_base.is_some() {
        return classify_base_url(env_base.as_deref(), env_key);
    }

    for name in ["settings.local.json", "settings.json"] {
        let path = config_dir.join(name);
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        if let Some((base, key)) = route_from_settings_value(&val) {
            return classify_base_url(Some(&base), key.or(env_key));
        }
    }

    RouteInfo {
        api_key: env_key,
        ..RouteInfo::default()
    }
}
