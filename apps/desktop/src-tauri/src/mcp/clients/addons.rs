mod install; mod vscode;

use super::Outcome;
use crate::mcp::{journal::write_private_json, sender::{client_id, plain_id}, CallContext};
use hud_core::{AgentKind, SessionStatus};
use hud_platform_win::{acl::private_file, jump_back::snapshot_processes};
use serde_json::{json, Value};
use std::{fs, io::Read, os::windows::process::CommandExt, path::{Path, PathBuf}, time::{Duration, Instant}};

pub use install::prepare; pub use vscode::install_bridge;
pub const CLIENTS: &[AgentKind] = &[AgentKind::DeepSeek, AgentKind::Pi, AgentKind::OhMyPi, AgentKind::StepCode, AgentKind::OpenCode, AgentKind::Kilo, AgentKind::MimoCode, AgentKind::Cline, AgentKind::RooCode];
const CHECK_IN_MS: i64 = 30_000;
const EXPIRE_MS: i64 = 60 * 60 * 1000;

fn directory(data: &Path, client: AgentKind) -> PathBuf { data.join("addons").join(client_id(client)) }

fn original_id(client: AgentKind, session: &str) -> Option<&str> {
    let prefix = format!("{}:", client_id(client));
    let id = session.strip_prefix(&prefix).unwrap_or(session);
    plain_id(id).then_some(id)
}

fn read(path: &Path) -> Option<Value> {
    if !path.is_file() { return None; }
    let mut bytes = Vec::new();
    private_file(path, false).ok()?.take(512 * 1024).read_to_end(&mut bytes).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn now() -> i64 { chrono::Utc::now().timestamp_millis() }

fn fresh(row: &Value, lifetime: i64) -> bool {
    row["at"].as_i64().is_some_and(|at| (0..=lifetime).contains(&now().saturating_sub(at)))
        && row["version"] == 1
}

fn presence(data: &Path, client: AgentKind, session: &str) -> Option<Value> {
    let raw = original_id(client, session)?;
    let value = read(&directory(data, client).join("sessions").join(format!("{raw}.json")))?;
    fresh(&value, CHECK_IN_MS).then_some(value)
}

pub fn reachable(data: &Path, client: AgentKind, session: &str) -> bool {
    presence(data, client, session).is_some()
}

fn boxes(data: &Path, client: AgentKind, session: &str) -> Option<PathBuf> {
    let raw = original_id(client, session)?;
    Some(directory(data, client).join("prompts").join(raw))
}

pub fn send(data: &Path, client: AgentKind, session: &str, id: &str, text: &str, steer: bool, model: Option<&str>) -> Outcome {
    let Some(observed) = presence(data, client, session) else {
        return Outcome::failed("The session has not checked in with its Agent HUD delivery add-on.");
    };
    if steer && (client != AgentKind::DeepSeek || observed["status"] != "running") {
        return Outcome::failed("DeepSeek Harness has no eligible active turn.");
    }
    if let Some(model) = model {
        if !offers_model(data, model) {
            return Outcome::failed("DeepSeek Harness does not offer the requested model.");
        }
    }
    let Some(directory) = boxes(data, client, session) else { return Outcome::failed("The client session id is invalid."); };
    let file_name = format!("{id}.json");
    let now = now();
    let lifetime = if steer { 7_000 } else { EXPIRE_MS };
    let model = model.and_then(|value| value.split_once('/')).map(|(provider, model)| json!({"provider":provider,"model":model}));
    let payload = json!({"id":id,"text":text,"at":now,"expiresAt":now + lifetime,"mode":if steer {"steer"} else {"queue"},"model":model});
    if let Err(error) = write_private_json(&directory, &file_name, &payload) { return Outcome::failed(error); }
    if !steer {
        return Outcome { reason: Some("Waiting for the client's Agent HUD delivery add-on.".into()), ..Outcome::success("queued") };
    }
    let result = wait(&directory.join(&file_name), Duration::from_secs(8));
    match result {
        Some(value) if value["steeredInto"].is_string() => Outcome { turn: value["steeredInto"].as_str().map(str::to_owned), ..Outcome::success("steered") },
        Some(value) if value["refused"].is_string() => Outcome::failed("DeepSeek Harness refused the steer."),
        Some(value) if value["expiredAt"].is_number() => Outcome::failed("DeepSeek Harness did not take the steer before it expired."),
        _ => Outcome::uncertain("DeepSeek Harness did not confirm the steer."),
    }
}

/// Ends the turn a DeepSeek Harness session runs, through the add-on's own
/// `cancel` — what Harness's stop button does — and waits for it. It may
/// name the turn it is for; the add-on then stops only that one and refuses
/// when another turn runs, so a stop never ends a turn the person did not
/// see. `interrupted` names the turn it stopped.
pub fn stop(data: &Path, client: AgentKind, session: &str, id: &str, turn: Option<&str>) -> Outcome {
    if client != AgentKind::DeepSeek {
        return Outcome::failed("Only DeepSeek Harness takes a stop through its delivery add-on.");
    }
    if presence(data, client, session).is_none() { return Outcome::failed("The session has not checked in with its Agent HUD delivery add-on."); }
    let Some(directory) = boxes(data, client, session) else { return Outcome::failed("The client session id is invalid."); };
    let file_name = format!("{id}.json");
    let now = now();
    let payload = json!({"id":id,"text":"","at":now,"expiresAt":now + 7_000,"mode":"stop","turn":turn});
    if let Err(error) = write_private_json(&directory, &file_name, &payload) { return Outcome::failed(error); }
    stop_outcome(&wait(&directory.join(&file_name), Duration::from_secs(9)).unwrap_or_default())
}

/// What the add-on answered a stop with: the turn it stopped, its refusal,
/// a stop it took without confirming, or one it never took.
fn stop_outcome(value: &Value) -> Outcome {
    if value["stoppedAt"].is_number() {
        return Outcome {
            turn: value["stopped"].as_str().map(str::to_owned),
            reason: Some("The turn was interrupted.".into()),
            ..Outcome::success("interrupted")
        };
    }
    if let Some(reason) = value["refused"].as_str() {
        return Outcome::failed(format!("DeepSeek Harness refused the stop: {reason}"));
    }
    if value["expiredAt"].is_number() {
        return Outcome::failed("DeepSeek Harness did not take the stop before it expired.");
    }
    if value["takenAt"].is_number() {
        Outcome::uncertain("DeepSeek Harness took the stop without confirming that the turn ended.")
    } else {
        Outcome::failed("DeepSeek Harness's add-on did not take the stop.")
    }
}

/// The turn a session's add-on last reported running, for a stop to name.
pub fn turn_of(data: &Path, client: AgentKind, session: &str) -> Option<String> {
    presence(data, client, session)?["turn"].as_str().filter(|turn| !turn.is_empty()).map(str::to_owned)
}

pub fn queue_result(data: &Path, client: AgentKind, session: &str, id: &str) -> Option<Outcome> {
    let folder = boxes(data, client, session)?;
    let path = folder.join(format!("{id}.json"));
    let row = read(&path)?;
    if row["startedAt"].is_number() { return Some(Outcome::success("started")); }
    if row["refused"].is_string() { return Some(Outcome::failed("The client add-on refused the prompt.")); }
    if row["uncertainAt"].is_number() { return Some(Outcome::uncertain("The client did not confirm acceptance.")); }
    if row["takenAt"].as_i64().is_some_and(|at| now().saturating_sub(at) > 90_000) {
        return Some(Outcome::uncertain("The client took the prompt without confirming acceptance."));
    }
    if row["expiredAt"].is_number() || row["expiresAt"].as_i64().is_some_and(|expiry| now() >= expiry) {
        return Some(Outcome::failed("The client did not take the prompt before it expired."));
    }
    None
}

fn wait(file: &Path, timeout: Duration) -> Option<Value> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(value) = read(file).filter(|row| {
            ["startedAt", "steeredInto", "refused", "expiredAt", "stoppedAt"].iter().any(|key| !row[*key].is_null())
        }) {
            return Some(value);
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    read(file)
}

fn records(path: &Path) -> impl Iterator<Item = (String, Value)> {
    fs::read_dir(path).into_iter().flatten().flatten().take(512).filter_map(|entry| {
        let path = entry.path();
        let id = path.file_stem()?.to_str()?;
        if path.extension()?.to_str()? != "json" || !plain_id(id) { return None; }
        Some((id.to_owned(), read(&path)?))
    })
}

fn host(data: &Path) -> Option<(String, Value)> {
    let source = directory(data, AgentKind::DeepSeek).join("hosts");
    records(&source).filter(|(pid, row)| pid.parse::<u32>().is_ok() && fresh(row, CHECK_IN_MS))
        .max_by_key(|(_, row)| (row["desktop"] == true, row["at"].as_i64()))
}

pub fn can_start(data: &Path) -> bool { host(data).is_some() || deepseek_present() }

pub fn offers_model(data: &Path, model: &str) -> bool {
    host(data).is_some_and(|(_, status)| catalog_has(&status, model))
}

fn catalog_has(status: &Value, model: &str) -> bool {
    status["models"]["groups"].as_array().into_iter().flatten().any(|group| {
        group["models"].as_array().into_iter().flatten().any(|row| {
            model.split_once('/').is_some_and(|(provider, id)| group["id"] == provider && row["id"] == id)
        })
    })
}

/// Whether the catalog offers `effort` for `model`, or for the default model
/// where none is named. A model that reports no levels takes the client's
/// own default, so any level is left to Harness.
fn effort_offered(status: &Value, model: Option<&str>, effort: &str) -> bool {
    let chosen = match model {
        Some(model) => Some(model.to_owned()),
        None => status["models"]["default"]["provider"].as_str().zip(status["models"]["default"]["model"].as_str())
            .map(|(provider, model)| format!("{provider}/{model}")),
    };
    let Some(chosen) = chosen else { return true };
    let mut levels = None;
    for group in status["models"]["groups"].as_array().into_iter().flatten() {
        for row in group["models"].as_array().into_iter().flatten() {
            if chosen.split_once('/').is_some_and(|(provider, id)| group["id"] == provider && row["id"] == id) {
                levels = row["supportedReasoningEfforts"].as_array();
            }
        }
    }
    levels.is_none_or(|levels| levels.iter().any(|level| level.as_str() == Some(effort)))
}

fn deepseek_present() -> bool {
    std::env::var_os("DSH_HOME").is_some_and(|path| !path.is_empty())
        || super::user_home().is_some_and(|home| home.join(".dsh").is_dir())
}

pub fn start(data: &Path, id: &str, cwd: &Path, text: &str, model: Option<&str>, effort: Option<&str>) -> Outcome {
    if host(data).is_none() { launch_desktop(data); }
    let Some((host, status)) = host(data) else { return Outcome::failed("No running DeepSeek Harness add-on is available."); };
    // The model and the thinking level are checked against the live catalog
    // before anything is asked of Harness, so a choice it does not offer
    // leaves no empty session behind.
    if model.is_some_and(|model| !catalog_has(&status, model)) {
        return Outcome::failed("DeepSeek Harness does not offer the requested model.");
    }
    if effort.is_some_and(|effort| !effort_offered(&status, model, effort)) {
        return Outcome::failed("DeepSeek Harness does not offer the requested reasoning effort for this model.");
    }
    let destination = directory(data, AgentKind::DeepSeek).join("starts").join(host);
    let model = model.and_then(|value| value.split_once('/')).map(|(provider, model)| json!({"provider":provider,"model":model}));
    let name = format!("{id}.json");
    if let Err(error) = write_private_json(&destination, &name, &json!({
        "id":id,"text":text,"cwd":cwd,"model":model,"reasoningEffort":effort,"at":now(),"expiresAt":now() + 20_000,
    })) { return Outcome::failed(error); }
    let value = wait(&destination.join(name), Duration::from_secs(12)).unwrap_or_default();
    let session = value["sessionId"].as_str().filter(|id| plain_id(id)).map(|id| format!("deepseek:{id}"));
    let mut outcome = if value["startedAt"].is_number() && session.is_some() {
        Outcome::success("started")
    } else if value["refused"].is_string() {
        Outcome::failed("DeepSeek Harness refused the requested session start.")
    } else {
        Outcome::uncertain("DeepSeek Harness did not confirm the new session.")
    };
    outcome.session = session;
    outcome
}

pub fn models(data: &Path) -> Result<Value, String> {
    let (_, host) = host(data).ok_or("No running DeepSeek Harness add-on is available.")?;
    let catalog = &host["models"];
    let groups = catalog["groups"].as_array().ok_or("DeepSeek Harness did not report a model catalog yet.")?;
    let mut models = Vec::new();
    for group in groups {
        let Some(provider) = group["id"].as_str() else { continue; };
        for model in group["models"].as_array().into_iter().flatten() {
            let Some(id) = model["id"].as_str() else { continue; };
            models.push(json!({
                "id":format!("{provider}/{id}"),
                "name":model["name"].as_str().unwrap_or(id),
                "supportedReasoningEfforts": model.get("supportedReasoningEfforts").cloned().unwrap_or(Value::Null),
                "defaultReasoningEffort": model.get("defaultReasoningEffort").cloned().unwrap_or(Value::Null),
            }));
        }
    }
    let default = catalog["default"]["provider"].as_str().zip(catalog["default"]["model"].as_str())
        .map(|(provider, model)| format!("{provider}/{model}"));
    Ok(json!({"default":default,"models":models,"defaultReasoningEffort":catalog.get("defaultReasoningEffort").cloned().unwrap_or(Value::Null)}))
}

pub fn desktop_host(data: &Path) -> bool {
    host(data).is_some_and(|(_, status)| status["desktop"] == true)
}

fn launch_desktop(data: &Path) {
    let mut command = std::process::Command::new("cmd");
    command.args(["/C", "start", "", "dsh://open"]).creation_flags(0x0800_0000);
    let _ = command.spawn();
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if host(data).is_some() { return; }
        std::thread::sleep(Duration::from_millis(200));
    }
}

pub struct Observed {
    pub agent: AgentKind,
    pub id: String,
    pub name: Option<String>,
    pub cwd: Option<String>,
    pub pid: Option<u32>,
    pub status: SessionStatus,
    pub at: i64,
}

pub fn observed(data: &Path) -> Vec<Observed> {
    CLIENTS.iter().flat_map(|client| {
        records(&directory(data, *client).join("sessions")).filter_map(move |(raw, value)| {
            if !fresh(&value, CHECK_IN_MS) { return None; }
            let status = match value["status"].as_str() {
                Some("running") => SessionStatus::Running,
                Some("waiting_input") => SessionStatus::WaitingInput,
                Some("waiting_approval") => SessionStatus::WaitingApproval,
                _ => SessionStatus::Idle,
            };
            let valid_text = |key: &str| value[key].as_str().filter(|text| text.len() < 1024).map(str::to_owned);
            Some(Observed {
                agent: *client, id: format!("{}:{raw}",client_id(*client)),
                name: valid_text("title"), cwd: valid_text("cwd"),
                pid:value["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()),
                status, at: value["at"].as_i64()?,
            })
        })
    }).collect()
}

pub fn caller(data: &Path, context: &CallContext, tool: &str, arguments: &Value) -> Option<(AgentKind, String)> {
    let processes = snapshot_processes();
    let mut pid = context.relay_pid;
    for _ in 0..8 {
        let process = processes.iter().find(|process| process.pid == pid)?;
        pid = process.parent_pid;
        for client in CLIENTS.iter().filter(|client| context.client_hint.is_none_or(|hint| hint == **client)) {
            let notes = directory(data, *client).join("calls").join(pid.to_string());
            let mut matching: Vec<_> = records(&notes).filter(|(_, row)| {
                fresh(row, 120_000) && row["tool"] == tool && row["arguments"] == *arguments
            }).filter_map(|(_, row)| row["session"].as_str().filter(|id| plain_id(id)).map(str::to_owned)).collect();
            matching.sort_unstable();
            matching.dedup();
            if let [session] = matching.as_slice() {
                return Some((*client, session.clone()));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steering_receipt_without_started_at_finishes_poll_immediately() {
        let directory = crate::test_support::TempDir::new().unwrap();
        let file = directory.path().join("receipt.json");
        fs::write(&file, r#"{"steeredInto":"turn-123"}"#).unwrap();
        let started = Instant::now();
        let receipt = wait(&file, Duration::from_secs(3)).unwrap();
        assert_eq!(receipt["steeredInto"], "turn-123");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    fn catalog() -> Value {
        json!({"models":{
            "default":{"provider":"deepseek","model":"chat"},
            "groups":[{"id":"deepseek","models":[
                {"id":"chat","supportedReasoningEfforts":["low","high"],"defaultReasoningEffort":"low"},
                {"id":"reasoner","supportedReasoningEfforts":null},
            ]}],
        }})
    }

    /// A thinking level is checked against the catalog of the model the
    /// session would run, and a model that reports no levels is left to
    /// Harness's own default.
    #[test]
    fn a_reasoning_effort_is_offered_only_where_the_catalog_lists_it() {
        let status = catalog();
        assert!(effort_offered(&status, Some("deepseek/chat"), "high"));
        assert!(!effort_offered(&status, Some("deepseek/chat"), "maximum"));
        assert!(effort_offered(&status, None, "low"), "the default model is the one checked");
        assert!(!effort_offered(&status, None, "maximum"));
        assert!(effort_offered(&status, Some("deepseek/reasoner"), "anything"));
        assert!(catalog_has(&status, "deepseek/reasoner"));
        assert!(!catalog_has(&status, "deepseek/absent"));
    }

    /// A stop is only asked of DeepSeek Harness, and only of a session that
    /// checked in; its add-on's answers are told apart.
    #[test]
    fn a_stop_is_refused_without_a_checked_in_deepseek_session() {
        let temp = crate::test_support::TempDir::new().unwrap();
        let data = temp.path().join("mcp");
        assert_eq!(stop(&data, AgentKind::Pi, "pi:fixt", "m-stop", None).state, "failed");
        assert_eq!(stop(&data, AgentKind::DeepSeek, "deepseek:fixt", "m-stop", Some("3")).state, "failed");
        assert_eq!(turn_of(&data, AgentKind::DeepSeek, "deepseek:fixt"), None);
        // A checked-in session reports the turn a stop would name.
        let sessions = directory(&data, AgentKind::DeepSeek).join("sessions");
        write_private_json(&sessions, "fixt.json", &json!({
            "at": now(), "version": 1, "status": "running", "turn": "3",
        })).unwrap();
        assert_eq!(turn_of(&data, AgentKind::DeepSeek, "deepseek:fixt").as_deref(), Some("3"));
    }

    /// The add-on's answers to a stop: the turn it ended, its refusal of a
    /// turn that is no longer the one running, one it took without
    /// confirming, and one it never took.
    #[test]
    fn the_add_ons_answers_to_a_stop_are_told_apart() {
        let stopped = stop_outcome(&json!({"stoppedAt": 1, "stopped": "3"}));
        assert_eq!((stopped.state, stopped.turn.as_deref()), ("interrupted", Some("3")));
        let waiting = stop_outcome(&json!({"stoppedAt": 1}));
        assert_eq!((waiting.state, waiting.turn.as_deref()), ("interrupted", None));
        assert_eq!(stop_outcome(&json!({"refused": "Turn 2 has ended; turn 3 is in progress now and was not stopped."})).state, "failed");
        assert_eq!(stop_outcome(&json!({"expiredAt": 1})).state, "failed");
        assert_eq!(stop_outcome(&json!({"takenAt": 1})).state, "uncertain");
        assert_eq!(stop_outcome(&json!({})).state, "failed");
    }
}
