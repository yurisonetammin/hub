//! Why the ACP route can or cannot be driven now, from what was found on
//! the disk and what is known of a server.
use super::super::route;
use super::Report;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(Default)]
pub enum SignIn {
    SignedIn,
    NotSignedIn,
    /// Nobody asked. Not the same as signed in.
    #[default]
    Unknown,
}

/// What a probe could not learn from the disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// What the server named itself at `initialize`, where one was started.
    pub server_version: Option<String>,
    pub sign_in: SignIn,
    /// An Antigravity program is running.
    pub running: bool,
    /// A turn Agent HUD sent is waiting for an answer to a permission
    /// request.
    pub awaiting_approval: bool,
}


/// Why the ACP route can or cannot be driven now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Ready,
    /// No command line on this computer.
    NotInstalled,
    /// The command line is older than is driven.
    OldVersion(String),
    /// The command line is there, but its version could not be read.
    UnknownVersion,
    NotSignedIn,
    /// Nobody asked the server whether it is signed in. Not the same as
    /// signed in, so nothing is claimed.
    SignInUnknown,
    /// Installed and usable, but no Antigravity program is running.
    NotStarted,
    /// Running, and a turn of Agent HUD's waits for the person.
    AwaitingApproval,
}

impl State {
    /// Whether a session can be started through the route now.
    pub fn ready(&self) -> bool {
        matches!(self, State::Ready | State::NotStarted | State::AwaitingApproval)
    }
}

/// How things stand, from what was found and what is known.
pub fn state(report: &Report, facts: &Facts) -> State {
    let Some(command_line) = report.command_line.as_ref() else {
        return State::NotInstalled;
    };
    let version = facts
        .server_version
        .clone()
        .or_else(|| command_line.version.clone());
    match version {
        Some(version) => {
            if let Some(words) = route::too_old(Some(&version)) {
                return State::OldVersion(words);
            }
        }
        None => return State::UnknownVersion,
    }
    if facts.sign_in == SignIn::NotSignedIn {
        return State::NotSignedIn;
    }
    if facts.sign_in == SignIn::Unknown {
        return State::SignInUnknown;
    }
    if facts.awaiting_approval {
        return State::AwaitingApproval;
    }
    if !facts.running {
        return State::NotStarted;
    }
    State::Ready
}

/// What the person is told of a state.
pub fn reason(state: &State, report: &Report) -> String {
    match state {
        State::Ready => "Antigravity's command line is installed, new enough and signed in.".to_owned(),
        State::NotInstalled => {
            let mut words = format!(
                "No Antigravity command line (agy.exe) was found in the {} places checked.",
                report.checked.len()
            );
            if let Some(launcher) = report.ide_launcher.as_ref() {
                words.push_str(&format!(
                    " An Antigravity IDE launcher was found at {}, which opens the IDE and is not the command line.",
                    launcher.path.display()
                ));
            }
            words
        }
        State::OldVersion(words) => words.clone(),
        State::UnknownVersion => match report.command_line.as_ref() {
            Some(entry) => format!(
                "The version of {} could not be read, so nothing is driven through it.",
                entry.path.display()
            ),
            None => "No command line was found.".to_owned(),
        },
        State::NotSignedIn => route::sign_in_words(),
        State::SignInUnknown => format!(
            "Nobody has asked {} whether it is signed in for the folder Agent HUD gives it. Start one to find out; until then nothing is claimed.",
            route::NAME
        ),
        State::NotStarted => format!(
            "No Antigravity program is running. {} is installed, and Agent HUD starts `agy {}` itself, so this blocks nothing; the Desktop and language-server ways need a running app.",
            route::NAME,
            route::ARGUMENTS.join(" ")
        ),
        State::AwaitingApproval => {
            "A turn Agent HUD sent is waiting for an answer to a permission request.".to_owned()
        }
    }
}

