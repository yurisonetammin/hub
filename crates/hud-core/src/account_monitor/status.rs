use crate::protocol::AgentKind;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read;
use std::time::Duration;

mod flashduty;

pub(crate) const INTERVAL: Duration = Duration::from_secs(300);

pub(crate) struct StatusPage {
    pub agent: AgentKind,
    url: &'static str,
    components: &'static [&'static str],
}

pub(crate) const STATUS_PAGES: &[StatusPage] = &[
    StatusPage {
        agent: AgentKind::ClaudeCode,
        url: "https://status.claude.com/api/v2/summary.json",
        components: &["Claude Code", "Claude API (api.anthropic.com)"],
    },
    StatusPage {
        agent: AgentKind::Codex,
        url: "https://status.openai.com/api/v2/summary.json",
        components: &["Codex", "Codex in ChatGPT Desktop", "Responses", "Login"],
    },
    StatusPage {
        agent: AgentKind::Copilot,
        url: "https://www.githubstatus.com/api/v2/summary.json",
        components: &["Copilot"],
    },
    StatusPage {
        agent: AgentKind::Cursor,
        url: "https://status.x.ai/api/compat/summary.json",
        components: &["IDE", "Dashboard", "cursor.com", "CLI", "Cloud Agents", "Review Agents", "Automations"],
    },
    StatusPage {
        agent: AgentKind::DeepSeek,
        url: "https://status.deepseek.com/",
        components: &[],
    },
    StatusPage {
        agent: AgentKind::MiniMax,
        url: "https://status.minimax.io/",
        components: &[],
    },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceIncident {
    pub status: String,
    pub components: Vec<String>,
    pub incident: Option<String>,
    pub page: String,
    pub checked_at_ms: i64,
}

pub(crate) fn check(page: &StatusPage) -> Result<Option<ServiceIncident>, ()> {
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| ())?;
    let response = client
        .get(page.url)
        .send()
        .map_err(|_| ())?
        .error_for_status()
        .map_err(|_| ())?;
    let now = chrono::Utc::now().timestamp_millis();
    if page.components.is_empty() {
        const LIMIT: u64 = 2 * 1024 * 1024;
        let mut body = String::new();
        if response.take(LIMIT + 1).read_to_string(&mut body).map_err(|_| ())? as u64 > LIMIT {
            return Err(());
        }
        flashduty::summarize(page.url, &body, now)
    } else {
        let summary: Value = response.json().map_err(|_| ())?;
        summarize(page, &summary, now)
    }
}

fn summarize(
    page: &StatusPage,
    summary: &Value,
    checked_at_ms: i64,
) -> Result<Option<ServiceIncident>, ()> {
    let components = summary["components"].as_array().ok_or(())?;
    let mut affected = Vec::new();
    let mut worst = (0, "");
    let mut found = false;
    for component in components {
        let Some(name) = component["name"]
            .as_str()
                    .filter(|name| page.components.contains(&component_name(page, name)))
        else {
            continue;
        };
        let Some(status) = component["status"].as_str() else {
            continue;
        };
        let rank = match status {
            "operational" => 0,
            "under_maintenance" => 1,
            "degraded_performance" => 2,
            "partial_outage" => 3,
            "major_outage" => 4,
            _ => continue,
        };
        found = true;
        if rank == 0 || rank < worst.0 {
            continue;
        }
        if rank > worst.0 {
            affected.clear();
            worst = (rank, status);
        }
        affected.push(name.to_owned());
    }
    if !found {
        return Err(());
    }
    if affected.is_empty() {
        return Ok(None);
    }
    let incident = summary["incidents"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|incident| {
            incident["components"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|component| {
                    component["name"]
                        .as_str()
                        .is_some_and(|name| affected.iter().any(|affected| name == affected))
                })
        })
        .and_then(|incident| incident["name"].as_str())
        .map(|name| name.chars().take(180).collect());
    let page_url = url::Url::parse(page.url)
        .map_err(|_| ())?
        .origin()
        .ascii_serialization();
    Ok(Some(ServiceIncident {
        status: worst.1.to_owned(),
        components: affected,
        incident,
        page: page_url,
        checked_at_ms,
    }))
}

fn component_name<'a>(page: &StatusPage, name: &'a str) -> &'a str {
    if page.agent == AgentKind::Cursor {
        name.strip_prefix("Grok Build and Cursor: ").unwrap_or(name)
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_named_components_contribute_to_the_incident() {
        let body = serde_json::json!({
            "components": [
                {"name":"Claude Code", "status": "degraded_performance"},
                {"name":"claude.ai", "status": "major_outage"}
            ],
            "incidents": [
                {"name":"Website", "components":[{"name":"claude.ai"}]},
                {"name":"Tool errors", "components":[{"name":"Claude Code"}]}
            ]
        });
        let incident = summarize(&STATUS_PAGES[0], &body, 1000).unwrap().unwrap();
        assert_eq!(incident.status, "degraded_performance");
        assert_eq!(incident.incident.as_deref(), Some("Tool errors"));
        assert_eq!(incident.components, vec!["Claude Code"]);
    }
}
