use super::{build_service_candidates, load_saved_daemons, rpc_post, ScanContext, ServiceCandidate, DISCOVERY_BUDGET};
use crate::agents::antigravity::os_probe;
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::{path::Path, time::{Duration, Instant}};
use uuid::Uuid;

pub enum LocalMessageError {
    Failed(String),
    Uncertain(Option<Uuid>),
}

fn candidates() -> Vec<ServiceCandidate> {
    let context = ScanContext::from_env(Vec::new(), chrono::Utc::now().timestamp_millis());
    let processes = os_probe::discover_processes();
    let saved = load_saved_daemons(&context);
    build_service_candidates(&processes, &saved, os_probe::listening_ports)
}

fn client() -> Result<Client, LocalMessageError> {
    Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none())
        .danger_accept_invalid_certs(true).connect_timeout(Duration::from_millis(650)).timeout(Duration::from_secs(2))
        .build().map_err(|_| LocalMessageError::Failed("Could not initialize Antigravity's local transport.".into()))
}

fn metadata() -> Value {
    json!({"ideName":"antigravity","extensionName":"antigravity","locale":"en","ideVersion":"unknown"})
}

fn conversation_endpoint(client: &Client, candidates: &[ServiceCandidate], id: Uuid) -> Option<ServiceCandidate> {
    let deadline = Instant::now() + DISCOVERY_BUDGET;
    let id = id.to_string();
    let mut fallback = None;
    for candidate in candidates {
        if Instant::now() >= deadline { break; }
        let loaded = rpc_post(client, candidate, "GetAllCascadeTrajectories", &json!({})).ok()
            .is_some_and(|value| value["trajectorySummaries"].get(&id).is_some());
        if loaded {
            return Some(candidate.clone());
        }
        if fallback.is_none() && rpc_post(client, candidate, "GetCascadeTrajectorySteps", &json!({
            "cascadeId":id,"stepOffset":u32::MAX
        })).is_ok() {
            fallback = Some(candidate.clone());
        }
    }
    fallback
}

fn verify_status(client: &Client, candidates: &[ServiceCandidate]) -> Option<(ServiceCandidate, Value)> {
    let deadline = Instant::now() + DISCOVERY_BUDGET;
    candidates.iter().take_while(|_| Instant::now() < deadline).find_map(|candidate| {
        let value = rpc_post(client, candidate, "GetUserStatus", &json!({"metadata":metadata()})).ok()?;
        value["userStatus"].is_object().then(|| (candidate.clone(), value))
    })
}

fn send(
    client: &Client, endpoint: &ServiceCandidate, id: Uuid, text: &str,
    strategy: &str, config: Option<Value>,
) -> Result<(), LocalMessageError> {
    let mut payload = json!({"metadata":metadata(),"cascadeId":id.to_string(),"items":[{"text":text}],"deliveryStrategy":strategy});
    if let Some(config) = config { payload["cascadeConfig"] = config; }
    rpc_post(client, endpoint, "SendUserCascadeMessage", &payload).map(|_| ()).map_err(|_| LocalMessageError::Uncertain(Some(id)))
}

pub fn send_local_message(id: Uuid, text: &str) -> Result<(), LocalMessageError> {
    let client = client()?;
    let candidates = candidates();
    let endpoint = conversation_endpoint(&client, &candidates, id)
        .ok_or_else(|| LocalMessageError::Failed("No running Antigravity service owns this conversation.".into()))?;
    send(&client, &endpoint, id, text, "MESSAGE_DELIVERY_STRATEGY_WHEN_IDLE", None)
}

pub fn start_local_conversation(folder: &Path, text: &str, model: Option<&str>) -> Result<Uuid, LocalMessageError> {
    let uri = url::Url::from_directory_path(folder)
        .map_err(|_| LocalMessageError::Failed("The Antigravity workspace path is invalid.".into()))?;
    let client = client()?;
    let candidates = candidates();
    let (endpoint, status) = verify_status(&client, &candidates)
        .ok_or_else(|| LocalMessageError::Failed("No running Antigravity service is available.".into()))?;
    let config = match model {
        Some(model) => Some(model_config(&status, model)
            .ok_or_else(|| LocalMessageError::Failed("The Antigravity service does not offer the requested model.".into()))?),
        None => None,
    };
    let started = rpc_post(&client, &endpoint, "StartCascade", &json!({
        "metadata":metadata(), "source":"CORTEX_TRAJECTORY_SOURCE_INTERACTIVE_CASCADE","workspaceUris":[uri.as_str()],
    })).map_err(|_| LocalMessageError::Uncertain(None))?;
    let id = started["cascadeId"].as_str().and_then(|id| Uuid::parse_str(id).ok())
        .ok_or(LocalMessageError::Uncertain(None))?;
    send(&client, &endpoint, id, text, "MESSAGE_DELIVERY_STRATEGY_UNSPECIFIED", config)?;
    Ok(id)
}

pub fn local_model_status() -> Result<Value, LocalMessageError> {
    let client = client()?;
    let candidates = candidates();
    verify_status(&client, &candidates).map(|(_, status)| status)
        .ok_or_else(|| LocalMessageError::Failed("No running Antigravity service returned available models.".into()))
}

fn model_config(status: &Value, wanted: &str) -> Option<Value> {
    let row = status["userStatus"]["cascadeModelConfigData"]["clientModelConfigs"].as_array()?.iter().find(|row| {
        row["disabled"] != true && [&row["modelOrAlias"]["model"], &row["modelOrAlias"]["alias"]]
            .iter().any(|id| id.as_str() == Some(wanted))
    })?;
    Some(json!({"plannerConfig":{"requestedModel":row["modelOrAlias"]}}))
}
