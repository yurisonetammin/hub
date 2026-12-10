use super::cli_native::{spawn_cli_delivery, validate_raw_id};
use super::Outcome;
use hud_core::{AgentKind, SessionView};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct GatewayConfig {
    pub port: u16,
    pub token: Option<String>,
}

impl Default for GatewayConfig {
    fn default() -> Self {
        Self { port: 18789, token: None }
    }
}

pub(crate) fn parse_gateway_config(val: &Value) -> GatewayConfig {
    let port = val["gateway"]["port"]
        .as_u64()
        .or_else(|| val["port"].as_u64())
        .and_then(|p| u16::try_from(p).ok())
        .filter(|&p| p > 0)
        .unwrap_or(18789);
    let token = val["gateway"]["auth"]["token"]
        .as_str()
        .or_else(|| val["auth"]["token"].as_str())
        .or_else(|| val["token"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    GatewayConfig { port, token }
}

fn load_gateway_config() -> GatewayConfig {
    let mut paths: Vec<PathBuf> = std::env::var_os("OPENCLAW_STATE_DIR")
        .map(|d| PathBuf::from(d).join("openclaw.json"))
        .into_iter()
        .collect();
    if let Some(home) = super::user_home() {
        paths.push(home.join(".openclaw").join("openclaw.json"));
    }
    for path in paths {
        let Ok(raw) = std::fs::read_to_string(path) else { continue };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else { continue };
        return parse_gateway_config(&val);
    }
    GatewayConfig::default()
}

pub fn send(data: &Path, target: &SessionView, id: &str, text: &str) -> Outcome {
    let Some(raw) = validate_raw_id(AgentKind::OpenClaw, &target.id) else {
        return Outcome::failed("The OpenClaw session id is invalid.");
    };
    let cfg = load_gateway_config();
    if let Ok(client) = reqwest::blocking::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_millis(600))
        .timeout(Duration::from_millis(1500))
        .build()
    {
        let url = format!("http://127.0.0.1:{}/api/sessions/{raw}/messages", cfg.port);
        let mut req = client.post(url).json(&json!({ "text": text, "message": text }));
        if let Some(token) = &cfg.token {
            req = req.bearer_auth(token);
        }
        if let Ok(resp) = req.send() {
            if resp.status().is_success() {
                return Outcome::success("started");
            }
        }
    }
    spawn_cli_delivery(
        data,
        AgentKind::OpenClaw,
        &raw,
        id,
        target.cwd.as_deref(),
        &["openclaw.exe", "openclaw.cmd", "openclaw"],
        &[
            "agent".to_owned(),
            "--session-id".to_owned(),
            raw.clone(),
            "--message".to_owned(),
            text.to_owned(),
        ],
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openclaw_gateway_port_and_token_with_defaults() {
        assert_eq!(parse_gateway_config(&json!({})), GatewayConfig { port: 18789, token: None });
        let custom = json!({"gateway":{"port":19001,"auth":{"token":"sec-123"}}});
        assert_eq!(
            parse_gateway_config(&custom),
            GatewayConfig { port: 19001, token: Some("sec-123".into()) }
        );
    }
}
