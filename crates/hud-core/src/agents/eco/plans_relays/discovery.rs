use super::{relay_origin, Route};
use crate::agents::{claude, codex, eco::deepseek, types::ScanContext};
use crate::protocol::AgentKind;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub(in crate::agents::eco) struct Target {
    pub(in crate::agents::eco) host: String,
    pub(super) origin: String,
    pub(super) api_key: Option<String>,
    pub(super) routes: Vec<Route>,
}

impl Target {
    pub(super) fn new(
        url: &str,
        api_key: Option<String>,
        agent: AgentKind,
        name: Option<&str>,
    ) -> Option<Self> {
        let (host, origin) = relay_origin(url)?;
        let (_, bare_host) = origin.split_once("://")?;
        let mut routes = vec![Route {
            agent,
            name: bare_host.to_owned(),
        }];
        if let Some(name) = name.filter(|name| !name.eq_ignore_ascii_case(bare_host)) {
            routes.push(Route {
                agent,
                name: name.to_ascii_lowercase(),
            });
        }
        if let Some(host) = url::Url::parse(&origin)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
        {
            if host != bare_host {
                routes.push(Route { agent, name: host });
            }
        }
        Some(Self {
            host,
            origin,
            api_key,
            routes,
        })
    }
}

pub(super) fn discover(ctx: &ScanContext) -> Vec<Target> {
    let mut targets = BTreeMap::<String, Target>::new();
    let mut add = |incoming: Option<Target>| {
        let Some(mut incoming) = incoming else { return };
        if let Some(target) = targets.get_mut(&incoming.host) {
            if target.api_key.is_none() {
                target.api_key = incoming.api_key.take();
            }
            for route in incoming.routes {
                if !target.routes.contains(&route) {
                    target.routes.push(route);
                }
            }
        } else {
            targets.insert(incoming.host.clone(), incoming);
        }
    };

    for (url_var, keys, agent) in [
        (
            "ANTHROPIC_BASE_URL",
            &["ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY"][..],
            AgentKind::ClaudeCode,
        ),
        ("OPENAI_BASE_URL", &["OPENAI_API_KEY"][..], AgentKind::Codex),
    ] {
        if let Ok(url) = std::env::var(url_var) {
            let key = keys.iter().find_map(|key| env_key(key));
            add(Target::new(&url, key, agent, None));
        }
    }
    if let Some((endpoint, key)) = deepseek::read_deepseek_route(ctx) {
        add(Target::new(
            &endpoint,
            Some(key),
            AgentKind::DeepSeek,
            Some("deepseek-account"),
        ));
    }
    for (dir, _) in claude::discover_config_dirs(ctx) {
        add(claude_target(&dir.join("settings.local.json")));
        add(claude_target(&dir.join("settings.json")));
    }
    for home in codex::providers::discover_codex_homes(ctx) {
        for target in codex_targets(&home.join("config.toml")) {
            add(Some(target));
        }
    }
    // OpenRouter is also used as a built-in route by OpenCode and other clients.
    if let Some(key) = env_key("OPENROUTER_API_KEY") {
        add(Target::new(
            "https://openrouter.ai",
            Some(key),
            AgentKind::OpenCode,
            Some("openrouter"),
        ));
    }
    targets.into_values().collect()
}

fn key(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn env_key(name: &str) -> Option<String> {
    std::env::var(name).ok().as_deref().and_then(key)
}

pub(super) fn claude_target(path: &Path) -> Option<Target> {
    let settings: Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    let env = settings.get("env")?;
    let url = env["ANTHROPIC_BASE_URL"].as_str()?;
    let token = ["ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY"]
        .iter()
        .find_map(|field| env[field].as_str().and_then(key));
    Target::new(url, token, AgentKind::ClaudeCode, None)
}

fn codex_targets(path: &Path) -> Vec<Target> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(doc) = raw.parse::<toml_edit::DocumentMut>() else {
        return Vec::new();
    };
    let Some(providers) = doc.get("model_providers").and_then(|item| item.as_table()) else {
        return Vec::new();
    };
    providers
        .iter()
        .filter_map(|(id, item)| {
            let config = item.as_table()?;
            let base_url = config.get("base_url")?.as_str()?;
            let token = config
                .get("experimental_bearer_token")
                .and_then(|item| item.as_str())
                .and_then(key)
                .or_else(|| {
                    config
                        .get("env_key")
                        .and_then(|item| item.as_str())
                        .and_then(env_key)
                });
            Target::new(base_url, token, AgentKind::Codex, Some(id))
        })
        .collect()
}
