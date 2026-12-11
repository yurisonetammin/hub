//! The wire-level half of the driver: writing an order, reading what the
//! server wrote, and what a turn's end means for what waited for it.
use super::super::route;
use super::super::state::{Ask, Queued, Turn, TurnEnd};
use super::super::wire::{self, AcpError, Line, Next, SessionOption};
use super::{refusal, Driver, IN_TURN, SAID};
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

impl Driver {
    pub(super) fn request(&mut self, method: &str, session: Option<&str>, params: Value) -> Result<u64, AcpError> {
        self.next_id += 1;
        let id = self.next_id;
        self.sent.push(method.to_owned());
        self.pending
            .insert(id, (method.to_owned(), session.map(str::to_owned)));
        self.conn.send(&wire::request(id, method, params))?;
        Ok(id)
    }

    /// Sends a request and waits for its answer. `uncertain` says what a
    /// missing answer is: the words left, and nobody can tell whether they
    /// were taken.
    pub(super) fn ask(&mut self, method: &str, params: Value, uncertain: bool) -> Result<Value, AcpError> {
        let id = self.request(method, None, params)?;
        self.await_reply(id, uncertain)
    }

    pub(super) fn await_reply(&mut self, id: u64, uncertain: bool) -> Result<Value, AcpError> {
        let deadline = Instant::now() + self.budget;
        loop {
            if let Some(outcome) = self.outcomes.remove(&id) {
                return outcome.map_err(|error| refusal(&error));
            }
            let now = Instant::now();
            if now >= deadline {
                let method = self
                    .pending
                    .remove(&id)
                    .map_or_else(String::new, |(method, _)| method);
                let words = format!("no answer came for {method} within {:?}", self.budget);
                return Err(if uncertain { AcpError::Uncertain(words) } else { AcpError::Failed(words) });
            }
            self.step(deadline - now)?;
        }
    }

    pub(super) fn step(&mut self, budget: Duration) -> Result<(), AcpError> {
        match self.conn.next(budget) {
            Next::Quiet => Ok(()),
            Next::Ended => Err(AcpError::Failed("the server's connection ended".to_owned())),
            Next::Line(Line::Other(_)) if !self.strict => Ok(()),
            Next::Line(Line::Other(_)) => Err(AcpError::Failed(
                "the server wrote something that is no message".to_owned(),
            )),
            Next::Line(Line::Json(value)) => {
                self.strict = true;
                self.handle(value)
            }
        }
    }

    pub(super) fn handle(&mut self, value: Value) -> Result<(), AcpError> {
        let id = value.get("id").cloned();
        let method = value["method"].as_str().map(str::to_owned);
        match (method, id) {
            (Some(method), Some(id)) => self.asked(&method, &id, &value),
            (Some(method), None) => self.told(&method, &value),
            (None, Some(id)) => self.answered(&id, &value),
            (None, None) => Ok(()),
        }
    }

    /// A request the server sent this side.
    pub(super) fn asked(&mut self, method: &str, id: &Value, value: &Value) -> Result<(), AcpError> {
        if method != "session/request_permission" {
            let words = format!("agent-hud does not answer {method}");
            return self.conn.send(&wire::refusal(id, &words));
        }
        let params = &value["params"];
        let session = params["sessionId"].as_str().unwrap_or_default().to_owned();
        let call = params["toolCall"]["toolCallId"].as_str().map(str::to_owned);
        let options = params["options"]
            .as_array()
            .map(|ways| {
                ways.iter()
                    .map(|way| {
                        (
                            way["optionId"].as_str().unwrap_or_default().to_owned(),
                            way["kind"].as_str().unwrap_or_default().to_owned(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.ask_ids += 1;
        self.asks.push(Ask {
            id: self.ask_ids,
            session: session.clone(),
            title: params["toolCall"]["title"].as_str().unwrap_or_default().to_owned(),
            kind: params["toolCall"]["kind"].as_str().map(str::to_owned),
            input: params["toolCall"]["rawInput"].clone(),
            options,
            question: call.as_deref().is_some_and(route::is_question),
            call,
            rpc: id.clone(),
        });
        self.shown(&session);
        Ok(())
    }

    /// A notification the server sent.
    pub(super) fn told(&mut self, method: &str, value: &Value) -> Result<(), AcpError> {
        if method != "session/update" {
            return Ok(());
        }
        let session = value["params"]["sessionId"].as_str().unwrap_or_default().to_owned();
        let update = &value["params"]["update"];
        let kind = update["sessionUpdate"].as_str().unwrap_or_default();
        if !IN_TURN.contains(&kind) {
            return Ok(());
        }
        self.shown(&session);
        let Some(turn) = self.turns.get_mut(&session) else {
            return Ok(());
        };
        let piece = if kind == "agent_message_chunk" {
            update["content"]["text"].as_str().map(|text| {
                turn.words.push_str(text);
                let over = turn.words.len().saturating_sub(SAID);
                let cut = (over..=turn.words.len()).find(|at| turn.words.is_char_boundary(*at));
                turn.words.drain(..cut.unwrap_or(0));
                ("assistant", "text", "assistant", text.to_owned())
            })
        } else if kind == "agent_thought_chunk" {
            update["content"]["text"].as_str().map(|text| ("thinking", "thinking", "thinking", text.to_owned()))
        } else if kind == "tool_call" || kind == "tool_call_update" {
            let key = update["toolCallId"].as_str().unwrap_or("tool");
            let text = update["title"].as_str().map(str::to_owned).or_else(|| {
                update.get("rawInput").filter(|value| !value.is_null()).map(|value| value.to_string())
            }).unwrap_or_else(|| kind.to_owned());
            Some(("tool", "tool", key, text))
        } else {
            None
        };
        if let Some((role, piece_kind, key, text)) = piece {
            self.pieces.push(super::super::state::TurnPiece {
                session,
                role: role.to_owned(),
                kind: piece_kind.to_owned(),
                key: key.to_owned(),
                text,
            });
        }
        Ok(())
    }

    /// The answer to a request this side sent.
    pub(super) fn answered(&mut self, id: &Value, value: &Value) -> Result<(), AcpError> {
        let Some(id) = id.as_u64() else {
            return Ok(());
        };
        let Some((method, session)) = self.pending.remove(&id) else {
            return Ok(());
        };
        let outcome = match value.get("error") {
            Some(error) => Err(error.clone()),
            None => Ok(value["result"].clone()),
        };
        if method != "session/prompt" {
            self.outcomes.insert(id, outcome);
            return Ok(());
        }
        let session = session.unwrap_or_default();
        let turn = self.turns.remove(&session).unwrap_or_default();
        let end = match &outcome {
            Ok(result) => TurnEnd {
                stop: result["stopReason"].as_str().map(str::to_owned),
                error: None,
                words: Some(turn.words.clone()).filter(|words| !words.trim().is_empty()),
            },
            Err(error) => TurnEnd {
                stop: None,
                error: Some(wire::error_words(error).1),
                words: Some(turn.words.clone()).filter(|words| !words.trim().is_empty()),
            },
        };
        self.ended.insert(session.clone(), end);
        self.outcomes.insert(id, outcome);
        self.flush(&session);
        Ok(())
    }

    pub(super) fn shown(&mut self, session: &str) {
        if let Some(turn) = self.turns.get_mut(session) {
            turn.shown = true;
        }
    }

    /// `session/prompt`, replied to once the turn shows itself or the
    /// server has had `quiet` to turn it down.
    pub(super) fn prompt(&mut self, session: &str, text: &str) -> Result<(), AcpError> {
        self.ended.remove(session);
        let id = self.request(
            "session/prompt",
            Some(session),
            json!({ "sessionId": session, "prompt": [{ "type": "text", "text": text }] }),
        )?;
        self.turns.insert(session.to_owned(), Turn::default());
        let quiet_at = Instant::now() + self.quiet;
        let hard_at = Instant::now() + self.budget;
        loop {
            if self.turns.get(session).is_some_and(|turn| turn.shown) {
                return Ok(());
            }
            if let Some(outcome) = self.outcomes.remove(&id) {
                return outcome.map(|_| ()).map_err(|error| refusal(&error));
            }
            let now = Instant::now();
            if now >= hard_at {
                self.turns.remove(session);
                self.pending.remove(&id);
                return Err(AcpError::Uncertain(format!(
                    "no answer came for session/prompt within {:?}; it must not be sent again",
                    self.budget
                )));
            }
            self.step(quiet_at.min(hard_at).saturating_duration_since(now))?;
            if !self.turns.get(session).is_some_and(|turn| turn.shown) && Instant::now() >= quiet_at {
                return Ok(());
            }
        }
    }

    pub(super) fn configure(&mut self, session: &str, options: &[SessionOption]) -> Result<(), AcpError> {
        for option in options {
            let id = self.request(
                "session/set_config_option",
                Some(session),
                json!({ "sessionId": session, "configOptionId": option.id, "value": option.value }),
            )?;
            self.await_reply(id, false).map_err(|error| {
                AcpError::Failed(format!(
                    "{} turned down {} {}: {}",
                    route::NAME,
                    option.id,
                    option.value,
                    error.words()
                ))
            })?;
        }
        Ok(())
    }

    pub(super) fn open_session(&mut self, session: &str, folder: &Path) -> Result<(), AcpError> {
        if self.open.contains(session) {
            return Ok(());
        }
        let method = if self.about.offers.contains("resume") {
            "session/resume"
        } else if self.about.offers.contains("load") {
            "session/load"
        } else {
            return Err(AcpError::Unsupported(format!(
                "{} cannot open an existing session",
                route::NAME
            )));
        };
        let mut params = json!({ "sessionId": session, "cwd": folder });
        if self.mcp.as_array().is_some_and(|rows| !rows.is_empty()) {
            params["mcpServers"] = self.mcp.clone();
        }
        self.ask(method, params, false)?;
        self.open.insert(session.to_owned());
        Ok(())
    }

    pub(super) fn close(&mut self, session: &str) -> bool {
        if !self.about.offers.contains("close") || !self.open.remove(session) {
            return false;
        }
        let Ok(id) = self.request("session/close", Some(session), json!({ "sessionId": session }))
        else {
            return false;
        };
        self.await_reply(id, false).is_ok()
    }

    /// What waited for the end of a turn in `session` goes in, in order.
    pub(super) fn flush(&mut self, session: &str) {
        let (mine, rest): (Vec<Queued>, Vec<Queued>) =
            std::mem::take(&mut self.queue).into_iter().partition(|q| q.session == session);
        self.queue = rest;
        for queued in mine {
            let sent = self
                .configure(&queued.session, &queued.options)
                .and_then(|()| self.prompt(&queued.session, &queued.text));
            if let Err(error) = sent {
                self.errors.push(error);
            }
        }
    }

    pub(super) fn prune(&mut self) {
        let pending = &self.pending;
        self.outcomes.retain(|id, _| pending.contains_key(id));
    }
}
