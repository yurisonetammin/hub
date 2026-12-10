use super::{codex_rpc::{Rpc, RpcError}, Outcome};
use hud_core::{agents::{codex::providers::discover_codex_homes, types::ScanContext}, SessionView};
use hud_platform_win::{codex_ipc::{codex_owner_available, steer_codex_turn, SteerError}, process::wake_codex_thread};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Value};
use std::{fs, path::{Path, PathBuf}};
use uuid::Uuid;

/// The program the last probe found for Codex CLI, without waiting for the
/// host: the person's own path first, then the self-installed CLI, then the
/// copy an app, an extension or the Store carries. Reporting state uses this
/// so a listing never blocks on a scan.
pub fn executable() -> Option<PathBuf> {
    hud_core::clients::installation_cached("codex", super::saved("codex").as_deref()).selected.map(PathBuf::from)
}

/// The program a real run takes: the same unified answer, with one
/// synchronous re-probe before giving up, so a Store-only install the last
/// background probe had not reached yet still runs.
fn run_executable() -> Option<PathBuf> {
    super::run_program("codex")
}

pub(in crate::mcp) fn homes() -> Vec<PathBuf> {
    discover_codex_homes(&ScanContext::from_env(Vec::new(), chrono::Utc::now().timestamp_millis()))
}

fn default_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME").filter(|path| !path.is_empty()).map(PathBuf::from)
        .or_else(|| super::user_home().map(|home| home.join(".codex")))
}

fn active_home(thread: Uuid, session: &SessionView) -> Option<PathBuf> {
    let id = thread.to_string();
    let stamp = chrono::DateTime::from_timestamp_millis(session.started_at_ms);
    let mut matching: Vec<_> = homes().into_iter().filter(|home| {
        if matches!(sqlite_thread(home, &id), Some(false)) || archived(home, &id) { return false; }
        if thread_open(home, &id) || sqlite_thread(home, &id) == Some(true) { return true; }
        stamp.into_iter().any(|at| [-1, 0, 1].into_iter().any(|day| {
            let date = (at + chrono::Duration::days(day)).format("%Y/%m/%d").to_string();
            has_rollout(&home.join("sessions").join(date), &id)
        }))
    }).collect();
    (matching.len() == 1).then(|| matching.pop()).flatten()
}

fn has_rollout(directory: &Path, id: &str) -> bool {
    let patterns = [format!("-{id}.jsonl"), format!("-{id}.jsonl.zst"), format!("-{id}.jsonl.zstd")];
    fs::read_dir(directory).into_iter().flatten().flatten().any(|row| {
        row.file_name().to_str().is_some_and(|name| patterns.iter().any(|pattern| name.ends_with(pattern)))
    })
}

fn archived(home: &Path, id: &str) -> bool { has_rollout(&home.join("archived_sessions"), id) }

fn sqlite_thread(home: &Path, id: &str) -> Option<bool> {
    let db = Connection::open_with_flags(home.join("state_5.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    let _ = db.busy_timeout(std::time::Duration::from_millis(120));
    let (archived, source, rollout): (i64, String, String) = db.query_row(
        "SELECT archived, source, rollout_path FROM threads WHERE id = ?1", [id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).optional().ok().flatten()?;
    if archived != 0 || source.trim_start().starts_with("{\"subagent\"") { return Some(false); }
    Some(Path::new(&rollout).is_file() || thread_open(home, id)).filter(|active| *active)
}

fn thread_open(home: &Path, id: &str) -> bool {
    let Ok(file) = fs::File::open(home.join("thread-writer-locks").join(format!("{id}.lock"))) else { return false; };
    matches!(file.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock))
}

pub fn owner_available() -> bool { codex_owner_available() }

pub fn desktop_installed() -> bool {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let roots = vec![
        local.as_ref().map(|root| root.join("Programs").join("Codex").join("Codex.exe")),
        local.as_ref().map(|root| root.join("OpenAI").join("Codex").join("Codex.exe")),
        local.as_ref().map(|root| root.join("Programs").join("OpenAI").join("Codex.exe")),
        local.as_ref().map(|root| root.join("Programs").join("ChatGPT").join("ChatGPT.exe")),
        local.as_ref().map(|root| root.join("OpenAI").join("ChatGPT").join("ChatGPT.exe")),
        local.as_ref().map(|root| root.join("Microsoft").join("WindowsApps").join("ChatGPT.exe")),
        local.as_ref().map(|root| root.join("Microsoft").join("WindowsApps").join("Codex.exe")),
        super::user_home().map(|root| root.join("AppData").join("Local").join("Programs").join("Codex").join("Codex.exe")),
    ];
    if roots.into_iter().flatten().any(|path| path.is_file()) { return true; }
    let Some(packages) = local.map(|root| root.join("Packages")) else { return false };
    std::fs::read_dir(packages).into_iter().flatten().flatten().any(|entry| {
        entry.file_name().to_string_lossy().starts_with("OpenAI.")
    })
}

pub fn thread_open_for(session: &SessionView) -> bool {
    let Ok(thread) = Uuid::parse_str(&session.id) else { return false };
    let Some(home) = active_home(thread, session).or_else(default_home) else { return false };
    thread_open(&home, &thread.to_string())
}

pub fn steer(thread: &str, id: &str, text: &str) -> Outcome {
    match tauri::async_runtime::block_on(steer_codex_turn(thread, &format!("agent-hud:{id}"), text)) {
        Ok(turn) => Outcome { turn: Some(turn), ..Outcome::success("steered") },
        Err(SteerError::Failed(reason)) => Outcome::failed(reason),
        Err(SteerError::Uncertain) => Outcome::uncertain("Codex Desktop did not confirm whether it steered this turn."),
    }
}

pub fn send(target: &SessionView, id: &str, text: &str) -> Outcome {
    let Ok(thread) = Uuid::parse_str(&target.id) else { return Outcome::failed("The Codex thread id is invalid."); };
    let Some(executable) = run_executable() else { return Outcome::failed("Codex CLI was not found."); };
    let Some(home) = active_home(thread, target) else { return Outcome::failed("Could not identify a single active Codex home for this thread."); };
    let mut server = match Rpc::open(&executable, Some(&home)) {
        Ok(server) => server,
        Err(error) => return Outcome::failed(error.to_string()),
    };
    let result = queue(&mut server, thread, id, text);
    server.finish();
    if result.state == "queued" { wake(result, &home, thread) } else { result }
}

fn queue(server: &mut Rpc, thread: Uuid, id: &str, text: &str) -> Outcome {
    match server.request("thread/queue/add", json!({
        "threadId":thread.to_string(),"clientUserMessageId":format!("agent-hud:{id}"),
        "input":[{"type":"text","text":text,"text_elements":[]}],
    })) {
        Ok(result) if result["queuedSubmission"].is_object() => Outcome::success("queued"),
        Err(RpcError::Rejected(reason)) => Outcome::failed(reason),
        _ => Outcome::uncertain("Codex did not confirm whether it queued the prompt."),
    }
}

fn wake(mut receipt: Outcome, home: &Path, thread: Uuid) -> Outcome {
    if !thread_open(home, &thread.to_string()) {
        let desktop_home = desktop_installed() && default_home().and_then(|path| path.canonicalize().ok())
            .is_some_and(|desktop| home.canonicalize().ok().as_ref() == Some(&desktop));
        receipt.reason = Some(if desktop_home && wake_codex_thread(thread) {
            "Queued; requested the Codex application to open the thread."
        } else {
            "Queued until Codex opens the thread."
        }.into());
    }
    receipt
}

pub fn start(id: &str, folder: &Path, text: &str, model: Option<&str>, effort: Option<&str>, assign_project: bool) -> Outcome {
    let desktop = desktop_installed();
    if desktop && (model.is_some() || effort.is_some()) {
        return Outcome::failed("Codex Desktop starts a new thread in its own model and reasoning effort.");
    }
    let Some(executable) = run_executable() else { return Outcome::failed("Codex CLI was not found."); };
    let Some(home) = default_home() else { return Outcome::failed("Codex home was not found."); };
    let mut server = match Rpc::open(&executable, Some(&home)) {
        Ok(server) => server,
        Err(error) => return Outcome::failed(error.to_string()),
    };
    let mut params = json!({"cwd": folder,"ephemeral":false});
    if desktop && assign_project {
        match super::codex_projects::for_folder(&mut server, folder) {
            Ok(Some(project)) => params["projectId"] = project.into(),
            Ok(None) => {}
            Err(reason) => return Outcome::failed(reason),
        }
    }
    if let Some(model) = model { params["model"] = model.into(); }
    if let Some(effort) = effort { params["reasoningEffort"] = effort.into(); }
    let started = match server.request("thread/start", params) {
        Ok(result) => result,
        Err(RpcError::Rejected(reason)) => return Outcome::failed(reason),
        Err(_) => return Outcome::uncertain("Codex did not confirm whether it created the thread."),
    };
    let Some(thread) = started["thread"]["id"].as_str().and_then(|value| Uuid::parse_str(value).ok()) else {
        return Outcome::uncertain("Codex created a thread without a recognized id.");
    };
    let materialized = server.request("thread/name/set", json!({"threadId":thread.to_string(),"name":"Agent HUD handoff"}));
    if materialized.is_err() {
        return Outcome::uncertain("Codex returned a thread id but did not confirm it was ready for a prompt.").in_session(thread.to_string());
    }
    if let Some(effort) = started["reasoningEffort"].as_str() {
        let _ = server.request("thread/settings/update", json!({"threadId":thread.to_string(),"effort":effort}));
    }
    let mut result = queue(&mut server, thread, id, text).in_session(thread.to_string());
    server.finish();
    if result.state == "queued" { result = wake(result, &home, thread); }
    result
}

pub fn models() -> Result<Value, String> {
    let executable = run_executable().ok_or("Codex CLI was not found.")?;
    let mut server = Rpc::open(&executable, default_home().as_deref()).map_err(|error| error.to_string())?;
    let mut models = Vec::new();
    let settings = server.request("config/read", json!({})).ok();
    let mut default = settings.as_ref().and_then(|value| value["config"]["model"].as_str()).map(str::to_owned);
    let mut cursor = Value::Null;
    for _ in 0..4 {
        let page = server.request("model/list", json!({"cursor":cursor})).map_err(|error| error.to_string())?;
        for row in page["data"].as_array().into_iter().flatten() {
            let Some(id) = row["id"].as_str().or_else(|| row["model"].as_str()) else { continue; };
            if default.is_none() && row["isDefault"] == true { default = Some(id.to_owned()); }
            let efforts = row.get("supportedReasoningEfforts").or_else(|| row.get("reasoningEfforts")).or_else(|| row.get("supported_reasoning_efforts")).cloned().unwrap_or(Value::Null);
            let default_effort = row.get("defaultReasoningEffort").or_else(|| row.get("default_reasoning_effort")).cloned().unwrap_or(Value::Null);
            models.push(json!({"id":id,"name":row["displayName"].as_str().unwrap_or(id),"supportedReasoningEfforts":efforts,"defaultReasoningEffort":default_effort}));
        }
        cursor = page["nextCursor"].clone();
        if !cursor.is_string() { break; }
    }
    Ok(json!({"models":models,"default":default}))
}
