mod install;

use super::Outcome;
use crate::mcp::{journal::write_private_json, sender::{client_id, plain_id}, CallContext};
use hud_core::{AgentKind, SessionStatus};
use hud_platform_win::{acl::private_file, jump_back::snapshot_processes};
use serde_json::{json, Value};
use std::{fs, io::Read, os::windows::process::CommandExt, path::{Path, PathBuf}, time::{Duration, Instant}};

pub use install::prepare;
pub const CLIENTS: &[AgentKind] = &[AgentKind::DeepSeek, AgentKind::Pi, AgentKind::OpenCode];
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
            ["startedAt", "steeredInto", "refused", "expiredAt"].iter().any(|key| !row[*key].is_null())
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

fn deepseek_present() -> bool {
    std::env::var_os("DSH_HOME").is_some_and(|path| !path.is_empty())
        || super::user_home().is_some_and(|home| home.join(".dsh").is_dir())
}

pub fn start(data: &Path, id: &str, cwd: &Path, text: &str, model: Option<&str>, effort: Option<&str>) -> Outcome {
    if host(data).is_none() { launch_desktop(data); }
    let Some((host, status)) = host(data) else { return Outcome::failed("No running DeepSeek Harness add-on is available."); };
    if model.is_some_and(|model| !catalog_has(&status, model)) {
        return Outcome::failed("DeepSeek Harness does not offer the requested model.");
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

pub fn workspace_folders() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = std::env::var_os("DSH_HOME").filter(|home| !home.is_empty()) { roots.push(PathBuf::from(home)); }
    if let Some(home) = super::user_home() { roots.push(home.join(".dsh")); }
    for root in roots {
        let Some(value) = read(&root.join("storages").join("workspace.json")) else { continue };
        let mut folders = Vec::new();
        collect_folders(&value, &mut folders);
        if !folders.is_empty() { return folders; }
    }
    Vec::new()
}

fn collect_folders(value: &Value, folders: &mut Vec<PathBuf>) {
    if folders.len() >= 10 { return; }
    if let Some(text) = value.as_str() {
        let path = PathBuf::from(text);
        if path.is_dir() && !folders.contains(&path) { folders.push(path); }
        return;
    }
    if let Some(object) = value.as_object() {
        for key in ["path", "folder", "cwd", "workspace"] {
            if let Some(text) = object.get(key).and_then(Value::as_str) {
                let path = PathBuf::from(text);
                if path.is_dir() && !folders.contains(&path) { folders.push(path); }
            }
        }
        for child in object.values() { collect_folders(child, folders); }
    }
    if let Some(list) = value.as_array() {
        for child in list { collect_folders(child, folders); }
    }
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
}
