use super::{path_executable, user_home, Outcome};
use crate::mcp::{journal::write_private_json, sender::plain_id};
use hud_platform_win::acl::{private_directory, private_file};
use serde_json::{json, Value};
use std::{fs, io::{Read, Write}, os::windows::process::CommandExt, path::{Path, PathBuf}, process::{Child, Command}, time::{Duration, Instant}};
use uuid::Uuid;

const PLUGIN: &str = include_str!("claude/register.ts");
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
const PROMPT_LIFETIME_MS: i64 = 3_600_000;
/// How long a start watches the process it opened: long enough for Claude
/// Code to come up and its plugin to check in, short enough that the caller's
/// tool call still answers.
const WATCH_WINDOW: Duration = Duration::from_millis(8_000);
const WATCH_POLL: Duration = Duration::from_millis(100);

mod trust;
mod start_receipts;
pub(crate) use start_receipts::PendingStarts;

pub fn executable() -> Option<PathBuf> {
    path_executable("claude.exe", user_home().into_iter().map(|home| home.join(".local/bin/claude.exe")))
}

pub(crate) fn is_project_trusted(folder: &Path) -> bool {
    trust::settings_file().and_then(|file| trust::is_trusted(&file, folder)) == Some(true)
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
    data["channelVersion"].as_u64().is_some_and(|version| version >= 1) && data["at"].as_i64().is_some_and(|time| (0..=20_000).contains(&(now - time)))
}

fn read_json(path: &Path) -> Option<Value> {
    let mut data = Vec::new();
    fs::File::open(path).ok()?.take(64 * 1024).read_to_end(&mut data).ok()?;
    serde_json::from_slice(&data).ok()
}

fn write_plugin_files(directory: &Path) -> Result<PathBuf, String> {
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
    Ok(root)
}

pub fn prepare_plugin(directory: &Path) -> Result<Value, String> {
    let root = write_plugin_files(directory)?;
    Ok(json!({"pluginDir":root,"command":executable(),"args":["--plugin-dir",root.to_string_lossy()]}))
}

/// Drops withdrawn files and prompts the plugin already claimed a minute ago.
pub fn sweep(directory: &Path) {
    let prompts = channel(directory).join("prompts");
    let Ok(folders) = fs::read_dir(&prompts) else { return };
    let now = chrono::Utc::now().timestamp_millis();
    for folder in folders.flatten() {
        let Ok(files) = fs::read_dir(folder.path()) else { continue };
        for file in files.flatten() {
            let path = file.path();
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("");
            if name.ends_with(".cancel") {
                if file_age_ms(&path, now) > 60_000 { let _ = fs::remove_file(&path); }
                continue;
            }
            let Some(value) = read_json(&path) else { continue };
            let stamp = value["takenAt"].as_i64().or(value["cancelledAt"].as_i64()).or(value["startedAt"].as_i64()).or(value["expiredAt"].as_i64());
            let settled = value["startedAt"].is_number() || value["refused"].is_string() || value["cancelledAt"].is_number() || value["expiredAt"].is_number();
            if stamp.is_some_and(|at| now.saturating_sub(at) > 60_000) && (settled || value["takenAt"].is_number()) {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

fn file_age_ms(path: &Path, now: i64) -> i64 {
    path.metadata().and_then(|meta| meta.modified()).ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|age| now.saturating_sub(age.as_millis() as i64))
        .unwrap_or(0)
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
    } else if result["cancelledAt"].is_number() {
        Some(Outcome::failed("The queued prompt was withdrawn."))
    } else if result["refused"].is_string() {
        Some(Outcome::failed("The Claude Code plugin refused the queued prompt."))
    } else if result["expiredAt"].is_number() {
        Some(Outcome::failed("The Claude Code session did not take the prompt before it expired."))
    } else if result["takenAt"].as_i64().is_some_and(|taken| chrono::Utc::now().timestamp_millis() - taken > 60_000) {
        Some(Outcome::uncertain("The Claude Code plugin took the prompt but did not confirm submission."))
    } else if result["expiresAt"].as_i64().is_some_and(|until| chrono::Utc::now().timestamp_millis() >= until) {
        Some(Outcome::failed("The Claude Code session did not take the prompt before it expired."))
    } else {
        None
    }
}

/// What a start saw of the process it opened, inside its watch window.
enum Watch {
    /// The process is gone before it opened a session: an early exit, or a
    /// trust confirmation that was declined.
    Exited,
    /// The session checked in with Agent HUD's plugin under the id this start
    /// chose, which only happens once Claude Code has begun the session.
    CheckedIn,
    /// Still running with nothing to show for it yet.
    Undecided,
}

/// Watches the process a start opened until it exits, its session checks in
/// with the plugin, or the window runs out.
fn watch(child: &mut Child, directory: &Path, session: &str, window: Duration, poll: Duration) -> Watch {
    let deadline = Instant::now() + window;
    loop {
        if checked_in(directory, session) { return Watch::CheckedIn; }
        if let Ok(Some(status)) = child.try_wait() {
            return if status.success() { Watch::Undecided } else { Watch::Exited };
        }
        if Instant::now() >= deadline { return Watch::Undecided; }
        std::thread::sleep(poll);
    }
}

/// The receipt a start answers with: opening a process, waiting for Claude
/// Code's own trust confirmation, and a first message that is confirmed are
/// three different things. A check-in shows the session opened. The
/// journal promotes it once it sees the matching first prompt.
fn receipt(seen: Watch, trust: trust::Step, session: String) -> Outcome {
    let waiting = match &trust { trust::Step::OwnConfirmation(note) => Some(*note), _ => None };
    match seen {
        Watch::Exited => Outcome::failed(match waiting {
            Some(_) => "Claude Code exited without opening its session; its own trust confirmation was not accepted.",
            None => "Claude Code exited before opening its session.",
        }),
        Watch::CheckedIn => start_receipts::checked_in_outcome().in_session(session),
        Watch::Undecided => match waiting {
            Some(note) => Outcome { reason: Some(note.into()), ..Outcome::success("awaiting_trust").in_session(session) },
            None => Outcome {
                reason: Some(match trust {
                    trust::Step::Recorded => "Agent HUD recorded trust for its isolated workspace folder in Claude Code's settings; Claude Code opened a terminal and its first message is not confirmed yet.".into(),
                    _ => "Claude Code opened a terminal using its own workspace and approval settings; its first message is not confirmed yet.".into(),
                }),
                ..Outcome::success("launched").in_session(session)
            },
        },
    }
}

pub fn start(directory: &Path, executable: &Path, folder: &Path, text: &str, model: Option<&str>, pending: &PendingStarts) -> Outcome {
    let trust = trust::before_start(directory, folder);
    if let trust::Step::Blocked(reason) = &trust { return Outcome::failed(reason.clone()); }
    let session = Uuid::new_v4().to_string();
    let Ok(root) = write_plugin_files(directory) else { return Outcome::failed("Claude Code plugin could not be prepared."); };
    let Some(plugin_dir) = root.to_str() else { return Outcome::failed("Claude Code plugin directory is unavailable."); };
    let mut command = Command::new(executable);
    command.args(["--session-id",&session,"--plugin-dir",plugin_dir]).current_dir(folder).creation_flags(CREATE_NEW_CONSOLE);
    if let Some(model) = model { command.args(["--model",model]); }
    if text.encode_utf16().count() >= 24_000 {
        return Outcome::failed("The initial prompt is too long for Claude Code's Windows command line.");
    }
    match command.args(["--",text]).spawn() {
        Ok(mut child) => {
            let seen = watch(&mut child, directory, &session, WATCH_WINDOW, WATCH_POLL);
            let outcome = receipt(seen, trust, session.clone());
            if outcome.state != "failed" {
                pending.track(session, child);
            }
            outcome
        }
        Err(error) => Outcome::failed(format!("Could not open Claude Code: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    const OWN: &str = "Claude Code is waiting for this folder's trust confirmation; accept its dialog to start working in this project.";

    /// A session check-in as the plugin writes it: the session id is the one
    /// the start chose, so only that start can be confirmed by it.
    fn check_in(directory: &Path, session: &str) {
        let folder = channel(directory).join("sessions");
        fs::create_dir_all(&folder).unwrap();
        write_private_json(&folder, &format!("{session}.json"), &json!({
            "at": chrono::Utc::now().timestamp_millis(), "channelVersion": 2,
        })).unwrap();
    }

    /// A process that stays up for a while, and one that is gone at once.
    fn running() -> Child {
        use std::process::Stdio;
        Command::new("cmd").args(["/c", "ping", "-n", "6", "127.0.0.1"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap()
    }
    fn gone() -> Child {
        Command::new("cmd").args(["/c", "exit", "3"]).spawn().unwrap()
    }

    #[test]
    fn a_process_that_is_only_open_is_not_a_started_message() {
        let temp = TempDir::new().unwrap();
        let mut child = running();
        let seen = watch(&mut child, temp.path(), "m-open", Duration::from_millis(300), Duration::from_millis(20));
        let _ = child.kill();
        let outcome = receipt(seen, trust::Step::Trusted, "m-open".into());
        assert_eq!(outcome.state, "launched");
        assert!(outcome.reason.as_deref().is_some_and(|reason| reason.contains("not confirmed yet")), "{:?}", outcome.reason);
    }

    #[test]
    fn an_untrusted_project_waits_for_the_clients_own_confirmation() {
        let outcome = receipt(Watch::Undecided, trust::Step::OwnConfirmation(OWN), "m-wait".into());
        assert_eq!(outcome.state, "awaiting_trust");
        assert_eq!(outcome.reason.as_deref(), Some(OWN));
        assert_eq!(outcome.session.as_deref(), Some("m-wait"));
    }

    #[test]
    fn accepting_the_dialog_and_checking_in_keeps_first_message_unconfirmed() {
        let outcome = receipt(Watch::CheckedIn, trust::Step::OwnConfirmation(OWN), "m-accepted".into());
        assert_eq!(outcome.state, "launched");
        assert!(outcome.reason.as_deref().is_some_and(|reason| reason.contains("first message is not confirmed")));
    }

    #[test]
    fn a_session_that_checks_in_stays_pending_until_prompt_evidence() {
        let temp = TempDir::new().unwrap();
        check_in(temp.path(), "m-checked");
        let mut child = running();
        let seen = watch(&mut child, temp.path(), "m-checked", Duration::from_secs(2), Duration::from_millis(20));
        let _ = child.kill();
        assert!(matches!(seen, Watch::CheckedIn));
        let outcome = receipt(seen, trust::Step::Recorded, "m-checked".into());
        assert_eq!(outcome.state, "launched");
        assert_eq!(outcome.session.as_deref(), Some("m-checked"));
    }

    #[test]
    fn another_sessions_check_in_never_confirms_this_start() {
        let temp = TempDir::new().unwrap();
        check_in(temp.path(), "m-other");
        assert!(!checked_in(temp.path(), "m-this"));
    }

    #[test]
    fn an_early_exit_is_reported_and_never_as_a_started_message() {
        let temp = TempDir::new().unwrap();
        let mut child = gone();
        let seen = watch(&mut child, temp.path(), "m-gone", Duration::from_secs(3), Duration::from_millis(20));
        assert!(matches!(seen, Watch::Exited));
        let outcome = receipt(seen, trust::Step::Trusted, "m-gone".into());
        assert_eq!(outcome.state, "failed");
        assert!(outcome.reason.as_deref().is_some_and(|reason| reason.contains("exited before opening its session")));
    }

    #[test]
    fn declining_the_trust_dialog_is_reported_as_a_declined_confirmation() {
        let temp = TempDir::new().unwrap();
        let mut child = gone();
        let seen = watch(&mut child, temp.path(), "m-declined", Duration::from_secs(3), Duration::from_millis(20));
        let outcome = receipt(seen, trust::Step::OwnConfirmation(OWN), "m-declined".into());
        assert_eq!(outcome.state, "failed");
        assert!(outcome.reason.as_deref().is_some_and(|reason| reason.contains("trust confirmation was not accepted")));
    }

    /// A start asked for twice must not open a second session, and the
    /// journal answers the repeat from the first attempt before this module
    /// runs; what this module owns is that a second start in the same
    /// workspace finds the trust it recorded and writes nothing again.
    #[test]
    fn a_second_start_in_the_same_workspace_writes_nothing_again() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("session-workspaces");
        let first = root.join("m-one");
        let second = root.join("m-two");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let home = temp.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let file = trust::settings_path(&home, None);
        fs::write(&file, "{\"numStartups\": 1}").unwrap();
        assert!(matches!(trust::before_start(temp.path(), &first), trust::Step::Recorded));
        let after_first = fs::read(&file).unwrap();
        assert!(matches!(trust::before_start(temp.path(), &second), trust::Step::Trusted));
        assert_eq!(fs::read(&file).unwrap(), after_first);
    }
}
