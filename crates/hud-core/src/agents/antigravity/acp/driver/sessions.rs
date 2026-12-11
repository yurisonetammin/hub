//! What is asked of a session: a new one, a message into one Agent HUD
//! started, an answer to a permission request, and what is read while a turn
//! runs.
use super::super::own::Noted;
use super::super::route;
use super::super::state::{Queued, Sent};
use super::super::wire::{self, AcpError, SessionOption};
use super::Driver;
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

impl Driver {
    pub fn new_session(
        &mut self,
        folder: &Path,
        text: &str,
        options: &[SessionOption],
    ) -> Result<String, AcpError> {
        route::no_command(text).map_err(AcpError::Failed)?;
        let made = self.ask(
            "session/new",
            json!({ "cwd": folder, "mcpServers": self.mcp }),
            true,
        )?;
        let session = made["sessionId"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| AcpError::Failed("the server named no session".to_owned()))?
            .to_owned();
        self.open.insert(session.clone());
        self.configure(&session, options)?;
        self.prompt(&session, text)?;
        if let Err(error) = self.notes.started(&session, folder) {
            self.unnoted = Some(error);
        }
        Ok(session)
    }

    /// `text` into `session`, which Agent HUD started through this server,
    /// opened in the folder it was started in. Nothing goes to a session it
    /// did not start, and the server is not asked about it.
    pub fn send(
        &mut self,
        session: &str,
        text: &str,
        options: &[SessionOption],
    ) -> Result<Sent, AcpError> {
        route::no_command(text).map_err(AcpError::Failed)?;
        let folder = match self.notes.folder_of(session) {
            Noted::In(folder) => folder,
            Noted::Nowhere => {
                return Err(AcpError::Failed(format!(
                    "Agent HUD did not start this session through {}",
                    route::NAME
                )));
            }
            Noted::Unreadable => {
                return Err(AcpError::Failed(
                    "Agent HUD's note of where it started this session cannot be read, so no message goes to it"
                        .to_owned(),
                ));
            }
        };
        if self.turn_running(session) {
            self.queue.push(Queued {
                session: session.to_owned(),
                text: text.to_owned(),
                options: options.to_vec(),
            });
            return Ok(Sent::Queued);
        }
        self.open_session(session, &folder)?;
        self.configure(session, options)?;
        self.prompt(session, text)?;
        let _ = self.notes.started(session, &folder);
        Ok(Sent::Sent)
    }

    /// Asks the server to stop the turn Agent HUD sent that runs in
    /// `session`. False where no such turn runs.
    pub fn cancel(&mut self, session: &str) -> bool {
        if !self.turn_running(session) {
            return false;
        }
        self.sent.push("session/cancel".to_owned());
        self.conn
            .send(&wire::notification("session/cancel", json!({ "sessionId": session })))
            .is_ok()
    }

    /// The person's answer to a permission request: an option's id, or none
    /// to cancel the request.
    pub fn answer(&mut self, ask: u64, option: Option<&str>) -> Result<(), AcpError> {
        self.answer_with(ask, option, None)
    }

    /// Answers a permission request. A question keeps `body`'s `answers`
    /// instead of dropping the person's reply.
    pub fn answer_with(&mut self, ask: u64, option: Option<&str>, body: Option<&Value>) -> Result<(), AcpError> {
        let at = self
            .asks
            .iter()
            .position(|waiting| waiting.id == ask)
            .ok_or_else(|| AcpError::Failed("no such request is waiting".to_owned()))?;
        let waiting = self.asks.remove(at);
        let mut outcome = match option {
            Some(option) => json!({ "outcome": "selected", "optionId": option }),
            None => json!({ "outcome": "cancelled" }),
        };
        if waiting.question {
            if let Some(answers) = body.and_then(|body| body.get("answers")).filter(|answers| !answers.is_null()) {
                outcome["answers"] = answers.clone();
            }
        }
        self.conn.send(&wire::response(&waiting.rpc, json!({ "outcome": outcome })))
    }

    /// Stops a turn an earlier run of Agent HUD left in `session`: it is
    /// opened in `folder`, its turn cancelled, and it is closed.
    pub fn halt(&mut self, session: &str, folder: &Path) -> Result<(), AcpError> {
        self.open_session(session, folder)?;
        self.cancel(session);
        self.close(session);
        Ok(())
    }

    /// Reads what the server wrote, for `budget`.
    pub fn pump(&mut self, budget: Duration) -> Result<(), AcpError> {
        let deadline = Instant::now() + budget;
        while Instant::now() < deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            self.step(left)?;
        }
        self.prune();
        Ok(())
    }

}
