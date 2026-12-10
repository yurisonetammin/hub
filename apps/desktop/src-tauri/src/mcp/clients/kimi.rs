use super::Outcome;
use hud_core::{AgentKind, SessionSource, SessionStatus, SessionView};
use serde_json::{json, Value};
use std::path::Path;

mod transport;
use transport::{Kap, KapError};

const PREFIX: &str = "kimi:kap:";

pub(super) fn desktop(session: &SessionView) -> bool {
    session.agent == AgentKind::Kimi
        && (session.id.starts_with(PREFIX) || session.client_surface.as_deref() == Some("desktop"))
}

pub(in crate::mcp) fn connected() -> bool {
    Kap::open().is_some()
}

fn raw_id(id: &str) -> Option<&str> {
    let id = id
        .strip_prefix(PREFIX)
        .or_else(|| id.strip_prefix("kimi:"))
        .unwrap_or(id);
    let id = id.strip_suffix(":main").unwrap_or(id);
    super::super::sender::plain_id(id).then_some(id)
}

pub(super) fn send(target: &str, id: &str, text: &str) -> Outcome {
    let Some(session) = raw_id(target) else {
        return Outcome::failed("The Kimi Code Desktop session id is invalid.");
    };
    let Some(kap) = Kap::open() else {
        return Outcome::failed("Kimi Code Desktop's local server is unavailable.");
    };
    if !kap
        .get(&format!("/api/v1/sessions/{session}"))
        .is_ok_and(|value| local_session(&value))
    {
        return Outcome::failed(
            "This Kimi Code Desktop session could not be verified as a local session.",
        );
    }
    kap.submit(session, id, text)
}

pub(super) fn start(id: &str, folder: &Path, text: &str) -> Outcome {
    let Some(kap) = Kap::open() else {
        return Outcome::failed("Open Kimi Code Desktop to start a session.");
    };
    let workspaces = match kap.get("/api/v1/workspaces") {
        Ok(value) => value,
        Err(_) => {
            return Outcome::failed("Kimi Code Desktop's local workspaces could not be read.")
        }
    };
    let workspace = workspaces["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| {
            row["root"]
                .as_str()
                .and_then(|root| super::super::directory_exists(Path::new(root)))
                .as_deref()
                == Some(folder)
        })
        .filter(|row| {
            row["environment_id"]
                .as_str()
                .is_none_or(|env| env == "local")
        })
        .max_by_key(|row| row["kind"] == "managed");
    // Kimi Code's own model, thinking level and permission mode: the KAP
    // server takes none of them from a start, so the session runs as the
    // person sees it in the desktop app (agenthub v0.7.5 `starts/kap.rs`).
    let mut body = json!({"workspace_root":folder,"title":"Agent HUD handoff"});
    if let Some(workspace_id) = workspace.and_then(|row| row["id"].as_str()) {
        body["workspace_id"] = json!(workspace_id);
        body.as_object_mut().unwrap().remove("workspace_root");
    }
    match kap.post("/api/v1/sessions", &body) {
        Ok(value) if local_session(&value) => {
            let Some(session) = value["id"]
                .as_str()
                .filter(|id| super::super::sender::plain_id(id))
            else {
                return Outcome::uncertain(
                    "Kimi Code Desktop did not identify the created session.",
                );
            };
            kap.submit(session, id, text)
                .in_session(format!("{PREFIX}{session}"))
        }
        Err(KapError::Refused) => Outcome::failed("Kimi Code Desktop rejected session creation."),
        _ => Outcome::uncertain("Kimi Code Desktop did not confirm session creation."),
    }
}

fn local_session(value: &Value) -> bool {
    value["archived"] != true
        && value["environment_id"]
            .as_str()
            .is_none_or(|environment| environment == "local")
        && value["host_id"].as_str().is_none_or(|host| host == "local")
}

pub(in crate::mcp) fn observed() -> Vec<SessionView> {
    let Some(kap) = Kap::open() else {
        return Vec::new();
    };
    let Ok(response) = kap.get("/api/v1/sessions?page_size=50&archived=false&sort=updated_at_desc")
    else {
        return Vec::new();
    };
    response["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| local_session(row))
        .filter_map(|row| {
            let id = row["id"]
                .as_str()
                .filter(|id| super::super::sender::plain_id(id))?;
            let status = match row["pending_interaction"].as_str() {
                Some("approval") => SessionStatus::WaitingApproval,
                Some("question") => SessionStatus::WaitingInput,
                _ => match row["activity"].as_str() {
                    Some("turn" | "background") => SessionStatus::Running,
                    _ => SessionStatus::Idle,
                },
            };
            let at = row["updated_at"]
                .as_str()
                .and_then(|stamp| chrono::DateTime::parse_from_rfc3339(stamp).ok())
                .map(|time| time.timestamp_millis())
                .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
            let mut session = SessionView::new_base(
                format!("{PREFIX}{id}"),
                AgentKind::Kimi,
                row["title"]
                    .as_str()
                    .unwrap_or("Kimi Code Desktop")
                    .to_owned(),
                row["environment_cwd"]
                    .as_str()
                    .or_else(|| row["workspace_root"].as_str())
                    .map(str::to_owned),
                None,
                status,
                String::new(),
                SessionSource::Hook,
                at,
            );
            session.client_surface = Some("desktop".into());
            Some(session)
        })
        .collect()
}

pub(in crate::mcp) fn confirmed(target: &str, id: &str) -> bool {
    let (Some(session), Some(kap)) = (raw_id(target), Kap::open()) else {
        return false;
    };
    let Ok(response) = kap.get(&format!(
        "/api/v1/sessions/{session}/agents/main/turns?page_size=5"
    )) else {
        return false;
    };
    response["turns"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|turn| {
            turn["items"].as_array().into_iter().flatten().any(|item| {
                item["type"] == "user_message"
                    && item["prompt_ids"]
                        .as_array()
                        .is_some_and(|ids| ids.iter().any(|value| value == id))
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, surface: Option<&str>) -> SessionView {
        let mut row = SessionView::new_base(
            id.into(), AgentKind::Kimi, "Fixture".into(), None, None,
            SessionStatus::Idle, String::new(), SessionSource::Hook, 0,
        );
        row.client_surface = surface.map(str::to_owned);
        row
    }

    /// Kimi Code's two identities are told apart by the session's own id and
    /// surface: the desktop app's sessions are the ones its KAP server lists,
    /// the command line's are not.
    #[test]
    fn the_desktop_app_and_the_command_line_are_told_apart() {
        assert!(desktop(&session("kimi:kap:s1", Some("desktop"))));
        assert!(desktop(&session("kimi:kap:s1", None)));
        assert!(!desktop(&session("kimi:s2", None)), "a command-line session is not a desktop one");
        assert!(!desktop(&session("kimi:s2", Some("cli"))));
        assert_eq!(raw_id("kimi:kap:s1"), Some("s1"));
        assert_eq!(raw_id("kimi:s2:main"), Some("s2"));
        assert_eq!(raw_id("kimi:kap:bad id"), None);
    }

    /// Only a session Kimi Code reports as local, unarchived and on this
    /// host is one Agent HUD may put a prompt into.
    #[test]
    fn only_a_local_unarchived_session_is_accepted() {
        assert!(local_session(&json!({"id":"s1","environment_id":"local","host_id":"local"})));
        assert!(local_session(&json!({"id":"s1"})), "an unreported environment is the local one");
        assert!(!local_session(&json!({"archived":true})));
        assert!(!local_session(&json!({"environment_id":"remote"})));
        assert!(!local_session(&json!({"host_id":"other"})));
    }
}
