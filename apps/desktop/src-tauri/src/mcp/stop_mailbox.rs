use super::{clients::Outcome, journal::write_private_json, sender::{client_id, plain_id, same_id}, McpHost};
use hud_core::{AgentKind, SessionSource, SessionView};
use hud_platform_win::{acl::{private_directory, private_file}, stop_delivery::stop_limit};
use serde_json::{json, Value};
use std::{fs, io::Read, path::{Path, PathBuf}};

const PROMPT_LIFETIME_MS: i64 = 60 * 60 * 1000;

fn mailbox(directory: &Path, agent: AgentKind, session: &str) -> Option<PathBuf> {
    stop_limit(agent)?;
    let prefix = format!("{}:", client_id(agent));
    let session = session.strip_prefix(&prefix).unwrap_or(session);
    plain_id(session).then(|| directory.join("stop-mailbox").join(client_id(agent)).join(session))
}

pub(super) fn supports(session: &SessionView) -> bool {
    stop_limit(session.agent).is_some()
}

pub(super) fn eligible(session: &SessionView) -> bool {
    session.source == SessionSource::Hook && session.pid.is_some() && supports(session)
}

pub(super) fn enqueue(directory: &Path, session: &SessionView, id: &str, text: &str) -> Outcome {
    if !eligible(session) { return Outcome::failed("This session has not checked in through its Windows completion hook."); }
    if session.agent == AgentKind::ZCode && text.chars().count() > 24_000 {
        return Outcome::failed("This ZCode completion hook accepts up to 24,000 characters.");
    }
    let Some(path) = mailbox(directory, session.agent, &session.id) else {
        return Outcome::failed("The completion hook session id is invalid.");
    };
    let result = (|| {
        private_directory(&directory.join("stop-mailbox"))?;
        private_directory(path.parent().ok_or("Completion hook client directory is unavailable.")?)?;
        private_directory(&path)?;
        let now = now_ms();
        write_private_json(&path, &format!("{id}.json"), &json!({
            "id":id, "text":text, "at":now, "expiresAt":now + PROMPT_LIFETIME_MS,
        }))
    })();
    match result {
        Ok(()) => Outcome { reason: Some("Waiting for the session's next completion hook.".into()), ..Outcome::success("queued") },
        Err(error) => Outcome::failed(error),
    }
}

fn get_json(path: &Path) -> Option<Value> {
    if !path.is_file() { return None; }
    let mut bytes = Vec::new();
    private_file(path, false).ok()?.take(256 * 1024).read_to_end(&mut bytes).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn now_ms() -> i64 { chrono::Utc::now().timestamp_millis() }

fn untouched(body: &Value) -> bool {
    body["text"].is_string() && body["takenAt"].is_null() && body["submittedAt"].is_null()
        && body["expiresAt"].as_i64().is_some_and(|until| until > now_ms())
}

pub(super) fn can_withdraw(directory: &Path, agent: AgentKind, session: &str, id: &str) -> bool {
    plain_id(id) && mailbox(directory, agent, session).and_then(|path| get_json(&path.join(format!("{id}.json"))))
        .is_some_and(|body| untouched(&body))
}

pub(super) fn withdraw(directory: &Path, agent: AgentKind, session: &str, id: &str) -> Result<(), String> {
    let path = mailbox(directory, agent, session).filter(|_| can_withdraw(directory, agent, session, id))
        .ok_or("This message can no longer be withdrawn.")?;
    write_private_json(&path, &format!("{id}.json"), &json!({"withdrawnAt":now_ms()}))
}

fn prompts(path: &Path) -> Vec<(String, Value)> {
    let mut found: Vec<_> = fs::read_dir(path).into_iter().flatten().take(2048).filter_map(|entry| {
        let path = entry.ok()?.path();
        let id = path.file_stem()?.to_str()?;
        if path.extension()?.to_str()? != "json" || !id.starts_with("m-") || !plain_id(id) { return None; }
        let body = get_json(&path)?;
        let at = body["at"].as_i64()?;
        (body["text"].is_string() && body["expiresAt"].as_i64().is_some_and(|until| until > now_ms()))
            .then(|| (at, id.to_owned(), body))
    }).collect();
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, id, body)| (id, body)).collect()
}

fn current_count(event: &super::StopEvent, path: &Path) -> u64 {
    if let Some(count) = event.loop_count { return count; }
    if event.stop_hook_active == Some(false) { return 0; }
    let record = get_json(&path.join("chain.json"));
    record.as_ref().filter(|body| body["at"].as_i64().is_some_and(|at| now_ms() - at < PROMPT_LIFETIME_MS))
        .and_then(|body| body["count"].as_u64()).unwrap_or(u64::from(event.stop_hook_active == Some(true)))
}

pub(super) fn queue_result(directory: &Path, agent: AgentKind, session: &str, id: &str) -> Option<Outcome> {
    let path = mailbox(directory, agent, session)?.join(format!("{id}.json"));
    let result = get_json(&path)?;
    if result["withdrawnAt"].is_number() {
        Some(Outcome::success("cancelled"))
    } else if result["submittedAt"].is_number() {
        Some(Outcome { reason: Some("Handed to the client's completion hook.".into()), ..Outcome::success("started") })
    } else if result["takenAt"].as_i64().is_some_and(|at| now_ms() - at > 8_000) {
        Some(Outcome::uncertain("The completion hook may have taken the prompt."))
    } else if result["expiresAt"].as_i64().is_some_and(|at| now_ms() >= at) {
        let _ = write_private_json(path.parent()?, &format!("{id}.json"), &json!({"expiredAt":now_ms()}));
        Some(Outcome::failed("The session did not report a completion before the prompt expired."))
    } else if result["expiredAt"].is_number() {
        Some(Outcome::failed("The session did not report a completion before the prompt expired."))
    } else { None }
}

impl McpHost {
    pub(super) fn claim_stop(&self, event: super::StopEvent) -> Value {
        let sessions = self.0.manager.snapshot().sessions;
        let Some(target) = sessions.iter().find(|session| {
            session.agent == event.agent && same_id(session, &event.session) && eligible(session) && session.parent_session_id.is_none()
        }) else { return Value::Null; };
        let gate = self.gate(&target.id);
        let _lock = gate.lock().unwrap();
        let Some(path) = mailbox(&self.0.directory, target.agent, &target.id).filter(|path| path.is_dir()) else { return Value::Null; };
        let count = current_count(&event, &path);
        let Some(limit) = stop_limit(event.agent) else { return Value::Null; };
        if count >= limit {
            let _ = fs::remove_file(path.join("chain.json"));
            return Value::Null;
        }
        let Some((id, prompt)) = prompts(&path).into_iter().next() else {
            let _ = fs::remove_file(path.join("chain.json"));
            return Value::Null;
        };
        let Some(text) = prompt["text"].as_str() else { return Value::Null; };
        if write_private_json(&path, "chain.json", &json!({"at":now_ms(),"count":count + 1})).is_err()
            || write_private_json(&path, &format!("{id}.json"), &json!({"takenAt":now_ms()})).is_err() {
            return Value::Null;
        }
        json!({"id":id,"text":text})
    }

    pub(super) fn acknowledge_stop(&self, event: super::StopEvent, id: &str) -> Value {
        if !id.starts_with("m-") || !plain_id(id) { return Value::Null; }
        let Some(path) = mailbox(&self.0.directory, event.agent, &event.session) else { return Value::Null; };
        let name = format!("{id}.json");
        let Some(taken) = get_json(&path.join(&name)).filter(|body| body["takenAt"].is_number()) else { return Value::Null; };
        let _ = write_private_json(&path, &name, &json!({"takenAt":taken["takenAt"],"submittedAt":now_ms()}));
        Value::Null
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> SessionView {
        SessionView::new_base("cursor:fixture".into(), AgentKind::Cursor, "Fixture".into(),
            None, Some(42), hud_core::SessionStatus::Idle, String::new(), SessionSource::Hook, now_ms())
    }

    #[test]
    fn successful_withdrawal_erases_the_prompt_and_preserves_a_cancelled_receipt() {
        let temp = crate::test_support::TempDir::new().unwrap();
        let data = temp.path().join("mcp");
        let session = session();
        let id = "m-fixture";
        assert_eq!(enqueue(&data, &session, id, "test prompt").state, "queued");
        withdraw(&data, session.agent, &session.id, id).unwrap();
        let path = mailbox(&data, session.agent, &session.id).unwrap();
        assert!(prompts(&path).is_empty());
        assert_eq!(queue_result(&data, session.agent, &session.id, id).unwrap().state, "cancelled");
        write_private_json(&path, "m-taken.json", &json!({"takenAt":now_ms()})).unwrap();
        assert!(withdraw(&data, session.agent, &session.id, "m-taken").is_err());
    }
}
