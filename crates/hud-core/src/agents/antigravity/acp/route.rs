//! Antigravity CLI's ACP route: `agy acp`, which Agent HUD runs with an
//! application data folder of its own, beside the command line's own
//! (`antigravity-cli`) and the desktop app's (`antigravity`) in the person's
//! Gemini folder.
//!
//! What is said here of the server was read from Agent HUD's upstream
//! measurements (`src/crates/agents/src/antigravity/acp.rs` at `16e5253`),
//! which were taken on Linux arm64 with a made-up key and endpoint and no
//! sign-in. **Nothing here was run against a real Antigravity Windows
//! install**: every statement about Windows behaviour is a statement about
//! what this port asks for, not about what was observed.
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Antigravity's command-line program.
pub const PROGRAM: &str = "agy";

/// The application data folder the server is given. It is the one choice of
/// where the server keeps its conversations, and it is made here alone.
///
/// Upstream measured that in the command line's own folder the server
/// resumes, at its first `session/new` or `session/resume`, every
/// conversation of that folder that is marked as in a turn, and that it
/// reads what the desktop app keeps in the same Gemini folder at its first
/// `session/new` and whenever it is asked for its list — so Agent HUD never
/// asks for the list, and keeps the folder of each session it starts itself.
pub const OWN_FOLDER: &str = "antigravity-agent-hud";

/// The folders Google's own programs keep theirs in. None of them is this
/// route's.
pub const OTHER_FOLDERS: [&str; 3] = ["antigravity", "antigravity-ide", "antigravity-cli"];

/// The oldest server this port drives, as its `initialize` names itself
/// (`agentInfo.version`). Older ones are refused before any session is made
/// or opened.
pub const OLDEST: &str = "1.5.22";

/// How long the server stays up after its last order. Upstream: a server
/// started anew writes a restart notice into every session it opens, each
/// time, which the model then reads with the next message.
pub const STAYS: Duration = Duration::from_secs(30 * 60);

/// What the program is given to be the server. Never
/// `--dangerously-skip-permissions`.
pub const ARGUMENTS: [&str; 3] = ["acp", "--app-data-dir", OWN_FOLDER];

/// What the person runs in a terminal to sign the server in, for the folder
/// named with it.
pub const SIGN_IN: [&str; 4] = ["acp", "--app-data-dir", OWN_FOLDER, "--login"];

/// Added to the server's environment.
pub const ENVIRONMENT: [(&str, &str); 1] = [("AGY_CLI_DISABLE_AUTO_UPDATE", "true")];

/// The name a sentence gives the route.
pub const NAME: &str = "Antigravity CLI";

/// The folder the server keeps its conversations in, by the person's home.
pub fn data_folder(home: &Path) -> PathBuf {
    home.join(".gemini").join(OWN_FOLDER)
}

/// A file, by the person's home folder, that Agent HUD keeps while it runs
/// the server: two servers on the folder take each other's turns, so one
/// copy of Agent HUD runs the server at a time.
pub fn lock_path(home: &Path) -> PathBuf {
    data_folder(home).join("agent-hud.lock")
}

/// The id Agent HUD keeps the server's session by.
pub fn session(server: &str) -> String {
    format!("antigravity:{server}")
}

/// The server's id of the session Agent HUD keeps by this one.
pub fn server_session(session: &str) -> &str {
    session.strip_prefix("antigravity:").unwrap_or(session)
}

/// Whether a permission request for the tool call of this id is a question
/// to the person rather than a tool's permission. No rule answers one.
pub fn is_question(call: &str) -> bool {
    call.starts_with("interaction_")
}

/// Why a turn failed, from the last words the server wrote in it: the
/// server ends such a turn as it ends any other (`end_turn`).
pub fn turn_failure(words: &str) -> Option<&str> {
    words.lines().rev().find_map(|line| {
        let said = line.trim_start().strip_prefix('⚠')?.trim_start();
        Some(said.strip_prefix("agent executor error:")?.trim())
    })
}

/// Whether `found` is at least `oldest`, as `initialize` names a version.
/// A version that is not dotted numbers is not at least anything.
pub fn version_at_least(found: &str, oldest: &str) -> bool {
    let parts = |text: &str| -> Option<Vec<u64>> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        if text.is_empty() {
            return None;
        }
        text.split('.')
            .map(|part| part.split(['-', '+']).next().unwrap_or(part).parse().ok())
            .collect()
    };
    let (Some(found), Some(oldest)) = (parts(found), parts(oldest)) else {
        return false;
    };
    for at in 0..found.len().max(oldest.len()) {
        let (f, o) = (
            found.get(at).copied().unwrap_or(0),
            oldest.get(at).copied().unwrap_or(0),
        );
        if f != o {
            return f > o;
        }
    }
    true
}

/// Why the server that named itself `version`, or not at all, is not driven.
pub fn too_old(version: Option<&str>) -> Option<String> {
    too_old_for(version, OLDEST, NAME)
}

/// Version gate parameterized by minimum version and client display name.
pub fn too_old_for(version: Option<&str>, oldest: &str, name: &str) -> Option<String> {
    let version = version.map(str::trim).filter(|v| !v.is_empty());
    match version {
        Some(version) if version_at_least(version, oldest) => None,
        Some(version) => Some(format!(
            "{name} {version} is older than {oldest}, the oldest Agent HUD drives: update it, then try again."
        )),
        None => Some(format!(
            "{name} did not say which version it is. Agent HUD drives {oldest} and later: update it, then try again."
        )),
    }
}

/// What the person is told when the server asks for a sign-in of its own.
pub fn sign_in_words() -> String {
    format!(
        "{NAME} is not signed in for the sessions Agent HUD starts. Run `agy {}` in a terminal, sign in, then try again.",
        SIGN_IN.join(" ")
    )
}

/// A server takes words that begin with a slash for a command, and answers
/// even one it does not know as it does a prompt it took.
pub fn no_command(text: &str) -> Result<(), String> {
    if text.trim_start().starts_with('/') {
        return Err("ACP servers take no slash commands from Agent HUD".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_driven_with_a_data_folder_of_its_own() {
        assert_eq!(ARGUMENTS, ["acp", "--app-data-dir", "antigravity-agent-hud"]);
        assert_eq!(SIGN_IN[..3], ARGUMENTS[..]);
        assert_eq!(SIGN_IN[3], "--login");
        assert_eq!(OLDEST, "1.5.22");
        assert_eq!(STAYS, Duration::from_secs(1800));
        let home = std::env::temp_dir().join("a");
        assert_eq!(
            lock_path(&home),
            home.join(".gemini/antigravity-agent-hud/agent-hud.lock")
        );
        assert_eq!(session("a"), "antigravity:a");
        assert_eq!(server_session("antigravity:a"), "a");
        assert_eq!(server_session("a"), "a");
    }

    #[test]
    fn its_folder_is_no_other_programs() {
        assert!(!OTHER_FOLDERS.contains(&OWN_FOLDER));
    }

    #[test]
    fn versions_are_compared_by_their_numbers() {
        assert!(version_at_least("1.5.22", OLDEST));
        assert!(version_at_least("1.5.24", OLDEST));
        assert!(version_at_least("1.6.0", OLDEST));
        assert!(version_at_least("2.0.0", OLDEST));
        assert!(version_at_least("1.5.22-rc1", OLDEST));
        assert!(!version_at_least("1.5.21", OLDEST));
        assert!(!version_at_least("1.5.9", OLDEST));
        assert!(!version_at_least("1.4.99", OLDEST));
        assert!(!version_at_least("", OLDEST));
        assert!(!version_at_least("unknown", OLDEST));
    }

    #[test]
    fn an_old_or_nameless_server_is_told_nothing() {
        assert_eq!(too_old(Some("1.5.24")), None);
        assert_eq!(too_old(Some(" 1.5.22 ")), None);
        let old = too_old(Some("1.5.20")).unwrap();
        assert!(old.starts_with("Antigravity CLI 1.5.20 is older than 1.5.22"), "{old}");
        let nameless = too_old(None).unwrap();
        assert!(nameless.contains("did not say which version"), "{nameless}");
        assert_eq!(too_old(Some("  ")), Some(nameless.clone()));
    }

    #[test]
    fn only_an_interaction_is_a_question() {
        assert!(is_question("interaction_7"));
        assert!(!is_question("35c266d8-77ef-4504-b6ef-51d8158af327"));
        assert!(!is_question(""));
    }

    #[test]
    fn a_failed_turn_is_told_by_its_last_words() {
        let said = "\n⚠ agent executor error: generating and executing: Error 403, Message: made-up failure\n\n";
        assert_eq!(
            turn_failure(said),
            Some("generating and executing: Error 403, Message: made-up failure")
        );
        let after = "Let me look.\n⚠ agent executor error: Error 500\n";
        assert_eq!(turn_failure(after), Some("Error 500"));
        assert_eq!(turn_failure("answer 1 from the endpoint"), None);
        assert_eq!(turn_failure("⚠ take care with this file"), None);
        assert_eq!(turn_failure(""), None);
    }

    #[test]
    fn a_slash_command_never_goes_to_a_server() {
        assert!(no_command("look at the failing test").is_ok());
        assert!(no_command("  /usage").is_err());
        assert!(no_command("/compact").is_err());
    }
}
