use crate::agents::{claude, codex, types::ScanContext};
use crate::protocol::AgentKind;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use url::Url;

pub(super) fn yaml(path: &Path) -> Option<Value> {
    const LIMIT: u64 = 1024 * 1024;
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(Value::Null),
        Err(_) => return None,
    };
    let mut text = String::new();
    file.take(LIMIT + 1).read_to_string(&mut text).ok()?;
    if text.len() as u64 > LIMIT {
        return None;
    }
    // Parsing errors can include credential values.
    serde_saphyr::from_str(&text).ok()
}

pub(super) fn official_endpoint(endpoint: &str) -> bool {
    Url::parse(endpoint).ok().is_some_and(|url| {
        url.scheme() == "https"
            && url.host_str() == Some("api.deepseek.com")
            && url.port_or_known_default() == Some(443)
            && url.username().is_empty()
            && url.password().is_none()
    })
}

pub(super) fn routed_keys(ctx: &ScanContext) -> BTreeMap<String, Vec<AgentKind>> {
    let mut routes = BTreeMap::<String, Vec<AgentKind>>::new();
    let mut add = |key: String, source| {
        if key.trim().is_empty() || key.starts_with('!') || key.chars().any(char::is_control) {
            return;
        }
        let clients = routes.entry(key.trim().to_owned()).or_default();
        if !clients.contains(&source) {
            clients.push(source);
        }
    };

    if let Some((_, key)) =
        super::read_deepseek_route(ctx).filter(|(endpoint, _)| official_endpoint(endpoint))
    {
        add(key, AgentKind::DeepSeek);
    }
    if let (Ok(base), Ok(key)) = (
        std::env::var("ANTHROPIC_BASE_URL"),
        std::env::var("ANTHROPIC_AUTH_TOKEN").or_else(|_| std::env::var("ANTHROPIC_API_KEY")),
    ) {
        if official_endpoint(&base) {
            add(key, AgentKind::ClaudeCode);
        }
    }
    for (config, _) in claude::discover_config_dirs(ctx) {
        let route = claude::routes::detect_route(&config);
        if route.base_url.as_deref().is_some_and(official_endpoint) {
            if let Some(key) = route.api_key {
                add(key, AgentKind::ClaudeCode);
            }
        }
    }
    for home in codex::providers::discover_codex_homes(ctx) {
        let (_, providers) = codex::providers::load_home_config(&home);
        for provider in providers
            .iter()
            .filter(|provider| official_endpoint(&provider.base_url))
        {
            if let Some(key) = provider.key(&|name| std::env::var(name).ok()) {
                add(key, AgentKind::Codex);
            }
        }
    }
    let mut pi_dirs: Vec<_> = ctx
        .homes
        .iter()
        .map(|home| home.join(".pi/agent"))
        .collect();
    if let Some(dir) = std::env::var_os("PI_CODING_AGENT_DIR").map(PathBuf::from) {
        if !pi_dirs.contains(&dir) {
            pi_dirs.push(dir);
        }
    }
    for dir in pi_dirs {
        let Ok(raw) = std::fs::read_to_string(dir.join("auth.json")) else {
            continue;
        };
        let Ok(auth) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some(entries) = auth.as_object() else {
            continue;
        };
        let providers = std::fs::read_to_string(dir.join("models.json"))
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .unwrap_or_default();
        for (id, credential) in entries {
            let entry = &providers["providers"][id];
            let is_official = match entry.get("baseUrl") {
                Some(url) => url.as_str().is_some_and(official_endpoint),
                None => id == "deepseek",
            };
            if !is_official || credential["type"] != "api_key" {
                continue;
            }
            if let Some(key) = credential["key"].as_str() {
                add(
                    std::env::var(key).unwrap_or_else(|_| key.to_owned()),
                    AgentKind::Pi,
                );
            }
        }
    }
    routes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_api_credentials_are_bound_to_the_official_origin() {
        assert!(official_endpoint("https://api.deepseek.com/v1"));
        assert!(!official_endpoint(
            "https://api.deepseek.com.example.test/v1"
        ));
        assert!(!official_endpoint("https://api.deepseek.com:8443/v1"));
        assert!(!official_endpoint("http://api.deepseek.com/v1"));
    }

    #[test]
    fn harness_reads_yaml_sections_and_inline_settings() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.yaml");
        std::fs::write(&path, "other:\n  baseURL: https://wrong.example\nllm-deepseek: {baseURL: https://routed.example, apiKeyEnv: ROUTE_KEY}\n").unwrap();
        let settings = yaml(&path).unwrap();
        assert_eq!(
            settings["llm-deepseek"]["baseURL"],
            "https://routed.example"
        );
        assert_eq!(settings["llm-deepseek"]["apiKeyEnv"], "ROUTE_KEY");
    }
}
