use super::Outcome;
use hud_core::agents::antigravity::service::{local_model_status, send_local_message, start_local_conversation, LocalMessageError};
use hud_platform_win::jump_back::snapshot_processes;
use serde_json::{json, Value};
use std::path::Path;
use uuid::Uuid;

pub fn running() -> bool {
    snapshot_processes().iter().any(|process| {
        let name = process.name.to_ascii_lowercase();
        name.contains("antigravity") || name == "agy.exe"
    })
}

fn session_id(session: &str) -> String { format!("antigravity:{session}") }

pub fn send(session: &str, text: &str) -> Outcome {
    let id = session.strip_prefix("antigravity:").unwrap_or(session);
    let Ok(id) = Uuid::parse_str(id) else { return Outcome::failed("Antigravity session id is invalid."); };
    match send_local_message(id, text) {
        Ok(()) => Outcome::success("queued"),
        Err(error) => mutation_error(error, false),
    }
}

#[allow(dead_code)]
pub fn start(folder: &Path, text: &str, model: Option<&str>) -> Outcome {
    match start_local_conversation(folder, text, model) {
        Ok(id) => Outcome::success("started").in_session(session_id(&id.to_string())),
        Err(error) => mutation_error(error, true),
    }
}

fn mutation_error(error: LocalMessageError, start: bool) -> Outcome {
    match error {
        LocalMessageError::Failed(reason) => Outcome::failed(reason),
        LocalMessageError::Uncertain(id) => {
            let mut outcome = Outcome::uncertain("Antigravity did not confirm whether it accepted the request.");
            if start { outcome.session = id.map(|id| session_id(&id.to_string())); }
            outcome
        }
    }
}

fn model_id(model: &Value) -> Option<&str> {
    model["model"].as_str().or_else(|| model["alias"].as_str()).filter(|id| !id.is_empty())
}

pub fn models() -> Result<Value, String> {
    let status = local_model_status().map_err(|error| match error {
        LocalMessageError::Failed(reason) => reason,
        LocalMessageError::Uncertain(_) => "Antigravity did not return its model catalog.".into(),
    })?;
    let data = &status["userStatus"]["cascadeModelConfigData"];
    let models: Vec<_> = data["clientModelConfigs"].as_array().into_iter().flatten().filter(|record| record["disabled"] != true)
        .filter_map(|record| {
            let id = model_id(&record["modelOrAlias"])?;
            let quota = record["quotaInfo"].as_object().map(|_| json!({
                "left":record["quotaInfo"]["remainingFraction"].as_f64().unwrap_or(0.0),
                "resetsAt":record["quotaInfo"]["resetTime"],
            }));
            Some(json!({"id":id,"name":record["label"].as_str().unwrap_or(id),"quota":quota}))
        }).collect();
    let default = model_id(&data["defaultOverrideModelConfig"]["modelOrAlias"]);
    Ok(json!({"default":default,"models":models}))
}
