use super::{path_executable, user_home, Outcome};
use crate::mcp::{journal::write_private_json, sender::plain_id};
use hud_platform_win::acl::{private_directory, private_file};
use serde_json::{json, Value};
use std::{fs, io::{Read, Write}, os::windows::process::CommandExt, path::{Path, PathBuf}, process::Command};
use uuid::Uuid;

const PLUGIN: &str = include_str!("claude/register.ts");
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
const PROMPT_LIFETIME_MS: i64 = 3_600_000;

pub fn executable() -> Option<PathBuf> {
    path_executable("claude.exe", user_home().into_iter().map(|home| home.join(".local/bin/claude.exe")))
}

pub fn models() -> Result<Value, String> {
    let default = std::env::var("ANTHROPIC_MODEL").ok().or_else(|| {
        let home = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from)
            .or_else(|| user_home().map(|home| home.join(".claude")))?;
        let content = read_json(&home.join("settings.json"))?;
        content["model"].as_str().map(str::to_owned)
    });
    Ok(json!({"models":[{"id":"opus","name":"Opus"},{"id":"sonnet","name":"Sonnet"},{"id":"haiku","name":"Haiku"}],
        "aliases":true,"default":default}))
}

fn channel(directory: &Path) -> PathBuf { directory.join("claude-channel") }

fn channel_id(session: &str) -> Option<&str> {
    let id = session.strip_prefix("claude:").unwrap_or(session);
    plain_id(id).then_some(id)
}

pub fn checked_in(directory: &Path, session: &str) -> bool {
    let Some(id) = channel_id(session) else { return false; };
    let file = channel(directory).join("sessions").join(format!("{id}.json"));
    let Some(data) = read_json(&file) else { return false; };
    let now = chrono::Utc::now().timestamp_millis();
    data["channelVersion"] == 1 && data["at"].as_i64().is_some_and(|time| (0..=20_000).contains(&(now - time)))
}

fn read_json(path: &Path) -> Option<Value> {
    let mut data = Vec::new();
    fs::File::open(path).ok()?.take(64 * 1024).read_to_end(&mut data).ok()?;
    serde_json::from_slice(&data).ok()
}

pub fn prepare_plugin(directory: &Path) -> Result<Value, String> {
    let root = directory.join("claude-plugin");
    private_directory(directory.parent().ok_or("Agent HUD data directory is unavailable.")?)?;
    private_directory(directory)?;
    let channel = channel(directory);
    for path in [&root, &root.join(".claude-plugin"), &root.join("hooks"), &channel, &channel.join("sessions"), &channel.join("prompts")] {
        private_directory(path)?;
    }
    write_private_json(&root.join(".claude-plugin"), "plugin.json", &json!({
        "name":"agent-hud","version":"1.0.0","description":"Delivers Agent HUD prompts to this running Claude Code session."
    }))?;
    write_private_json(&root.join("hooks"), "hooks.json", &json!({"modules":["./register.ts"]}))?;
    let literal = serde_json::to_string(&channel).map_err(|error| error.to_string())?;
    let patch = PLUGIN.replace("__AGENT_HUD_CHANNEL__", &literal);
    let file = root.join("hooks").join("register.ts");
    let temporary = root.join("hooks").join(format!(".write-{}", Uuid::new_v4()));
    let result = (|| {
        let mut handle = private_file(&temporary, true)?;
        handle.write_all(patch.as_bytes())?;
        handle.sync_all()?;
        drop(handle);
        fs::rename(&temporary, &file)
    })();
    if result.is_err() { let _ = fs::remove_file(&temporary); }
    result.map_err(|error| format!("Claude Code plugin could not be prepared: {error}"))?;
    Ok(json!({"pluginDir":root,"command":executable(),"args":["--plugin-dir",root.to_string_lossy()]}))
}

pub fn send(directory: &Path, session: &str, request_id: &str, text: &str, as_user: bool) -> Outcome {
    let Some(id) = channel_id(session) else { return Outcome::failed("Claude Code session id is invalid."); };
    if !checked_in(directory, session) {
        return Outcome::failed("Start or resume the session with the Agent HUD Claude Code plugin.");
    }
    let prompts = channel(directory).join("prompts").join(id);
    let now = chrono::Utc::now().timestamp_millis();
    let prompt = json!({"id":request_id,"text":text,"at":now,"expiresAt":now + PROMPT_LIFETIME_MS,"asUser":as_user});
    match write_private_json(&prompts, &format!("{request_id}.json"), &prompt) {
        Ok(()) => Outcome { reason: Some("Waiting for the Claude Code plugin to take the prompt.".into()), ..Outcome::success("queued") },
        Err(error) => Outcome::failed(error),
    }
}

pub fn queue_result(directory: &Path, session: &str, id: &str) -> Option<Outcome> {
    let session = channel_id(session)?;
    let path = channel(directory).join("prompts").join(session).join(format!("{id}.json"));
    let result = read_json(&path)?;
    if result["startedAt"].is_number() {
        Some(Outcome::success("started"))
    } else if result["refused"].is_string() {
        Some(Outcome::failed("The Claude Code plugin refused the queued prompt."))
    } else if result["expiredAt"].is_number() {
        Some(Outcome::failed("The Claude Code session did not take the prompt before it expired."))
    } else if result["takenAt"].as_i64().is_some_and(|taken| chrono::Utc::now().timestamp_millis() - taken > PROMPT_LIFETIME_MS) {
        Some(Outcome::uncertain("The Claude Code plugin took the prompt but did not confirm submission."))
    } else if result["expiresAt"].as_i64().is_some_and(|until| chrono::Utc::now().timestamp_millis() >= until) {
        Some(Outcome::failed("The Claude Code session did not take the prompt before it expired."))
    } else {
        None
    }
}

pub fn start(directory: &Path, folder: &Path, text: &str, model: Option<&str>) -> Outcome {
    let Some(executable) = executable() else { return Outcome::failed("Claude Code executable was not found."); };
    let session = Uuid::new_v4().to_string();
    let Ok(plugin) = prepare_plugin(directory) else { return Outcome::failed("Claude Code plugin could not be prepared."); };
    let Some(plugin_dir) = plugin["pluginDir"].as_str() else { return Outcome::failed("Claude Code plugin directory is unavailable."); };
    let mut command = Command::new(executable);
    command.args(["--session-id",&session,"--plugin-dir",plugin_dir]).current_dir(folder).creation_flags(CREATE_NEW_CONSOLE);
    if let Some(model) = model { command.args(["--model",model]); }
    if text.encode_utf16().count() >= 24_000 {
        return Outcome::failed("The initial prompt is too long for Claude Code's Windows command line.");
    }
    match command.args(["--",text]).spawn() {
        Ok(mut child) => {
            match child.try_wait() {
                Ok(Some(status)) if !status.success() => return Outcome::failed("Claude Code exited before opening its session."),
                _ => {}
            }
            let mut result = Outcome::success("started").in_session(session);
            result.reason = Some("Claude Code opened a terminal using its own workspace and approval settings.".into());
            result
        }
        Err(error) => Outcome::failed(format!("Could not open Claude Code: {error}")),
    }
}
