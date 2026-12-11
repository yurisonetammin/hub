use std::{path::Path, sync::atomic::Ordering};

use hud_core::lan::auth::{AuthContext, Scope};
use serde_json::{json, Value};

use super::{http::Request, server::Context};
use crate::workspace::{canonical_id, git, managed, media, memory::truncate_utf8, workflow, Store};

pub(super) struct Failure {
    pub status: u16,
    pub code: &'static str,
    pub message: Option<String>,
}

impl Failure {
    pub fn new(status: u16, code: &'static str) -> Self {
        Self {
            status,
            code,
            message: None,
        }
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self {
            status: 409,
            code: "action_unavailable",
            message: Some(message),
        }
    }
}

fn require(session: &AuthContext, scope: Scope) -> Result<(), Failure> {
    session
        .allows(scope)
        .map_err(|_| Failure::new(403, "scope_denied"))
}

pub(super) fn get(context: &Context, session: &AuthContext, request: &Request) -> Result<Value, Failure> {
    match request.route.as_str() {
        "/snapshot" => {
            require(session, Scope::Sessions)?;
            let room = request.query("room");
            let chat = request.query("chat");
            if chat.is_some() {
                require(session, Scope::Timeline)?;
            }
            snapshot(context, room.as_deref(), chat.as_deref()).map_err(Into::into)
        }
        "/attention" => {
            require(session, Scope::Answer)?;
            let allow = context.risk.load(Ordering::Acquire);
            let mut rows = context.store.inbox_extra()?;
            for row in &mut rows {
                row["desktopOnly"] =
                    json!(row["kind"] == "managed_approval" && protected(&row["approval"]) && !allow);
            }
            Ok(json!({"items":rows,"allowHighRisk":allow}))
        }
        "/diff/summary" => {
            require(session, Scope::Files)?;
            let room = required_query(request, "room")?;
            let root = context.store.root(&room)?;
            let checkout = if let Some(chat) = request.query("chat") {
                let entry = context.store.chat(&canonical_id(&chat)?)?;
                if entry.room != room || !git::contains(&entry.cwd, &root) {
                    return Err(Failure::new(403, "checkout_denied"));
                }
                entry.cwd
            } else {
                root
            };
            let dir = Path::new(&checkout)
                .canonicalize()
                .map_err(|_| Failure::new(404, "checkout_missing"))?;
            let current = git::git(
                &dir,
                &["diff", "--no-ext-diff", "--no-textconv", "--stat", "HEAD", "--"],
            )?;
            let status = git::git(
                &dir,
                &[
                    "--no-optional-locks",
                    "-c",
                    "core.fsmonitor=false",
                    "status",
                    "--short",
                    "--branch",
                    "--untracked-files=normal",
                    "--",
                ],
            )?;
            Ok(json!({"stat":truncate_utf8(&current,24000),"status":truncate_utf8(&status,24000)}))
        }
        _ => Err(Failure::new(404, "not_found")),
    }
}

fn required_query(request: &Request, key: &str) -> Result<String, Failure> {
    let value = request
        .query(key)
        .ok_or_else(|| Failure::new(400, "bad_request"))?;
    canonical_id(&value).map_err(Into::into)
}

pub(super) fn post(
    context: &Context,
    session: &AuthContext,
    path: &str,
    value: Value,
) -> Result<Value, Failure> {
    match path {
        "/chat/send" => {
            require(session, Scope::Send)?;
            let chat = id(&value, "chat")?;
            assert_active(&context.store, &chat)?;
            let entry = context.store.chat(&chat)?;
            if entry.sandbox == "danger-full-access" && !context.risk.load(Ordering::Acquire) {
                return Err(Failure::new(403, "desktop_approval_required"));
            }
            let request = id(&value, "request")?;
            let text = text(&value, "text", 24000)?;
            context.service.command(
                &context.store,
                managed::Action::Send {
                    chat,
                    request,
                    text,
                    attachments: Vec::new(),
                },
            )?;
        }
        "/chat/stop" => {
            require(session, Scope::Stop)?;
            let chat = id(&value, "chat")?;
            assert_active(&context.store, &chat)?;
            context
                .service
                .command(&context.store, managed::Action::Stop { chat })?;
        }
        "/resolve" => resolve(context, session, &value)?,
        _ => return Err(Failure::new(404, "not_found")),
    }
    Ok(json!({"accepted":true}))
}

fn snapshot(context: &Context, room: Option<&str>, chat: Option<&str>) -> Result<Value, String> {
    let sequence = context.bus.current();
    let room = room.map(canonical_id).transpose()?;
    let snapshot = context.store.snapshot(room.as_deref())?;
    let projects = snapshot["projects"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|project| json!({"id":project["id"],"name":project["name"],"rooms":project["rooms"]}))
        .collect::<Vec<_>>();
    let selected = snapshot["room"].as_str();
    let chats = selected
        .map(|room| context.store.chats(room))
        .transpose()?
        .unwrap_or_default();
    let chats = chats.into_iter().map(|chat| json!({"id":chat["id"],"name":chat["name"],"engine":chat["engine"],"status":chat["status"]})).collect::<Vec<_>>();
    let mut result =
        json!({"projects":projects,"room":selected,"chats":chats,"seq":sequence,"epoch":context.epoch});
    if let Some(chat) = chat {
        let chat = canonical_id(chat)?;
        if !chats.iter().any(|entry| entry["id"] == chat) {
            return Err("Select an active chat in the selected room.".into());
        }
        let row = context.store.chat_snapshot(&chat)?;
        let rows = row["messages"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        let messages = rows
            .iter()
            .skip(rows.len().saturating_sub(100))
            .map(|message| {
                json!({"key":message["key"],"role":message["role"],"kind":message["kind"],
                "text":truncate_utf8(message["text"].as_str().unwrap_or(""),24000)})
            })
            .collect::<Vec<_>>();
        result["chat"] = json!({"id":chat,"status":row["status"],"messages":messages});
    }
    Ok(result)
}

fn assert_active(store: &Store, chat: &str) -> Result<(), Failure> {
    let active: bool = store
        .connect()?
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM managed_chat c JOIN bot b ON b.session='managed:' || c.id
        WHERE c.id=?1 AND b.archived=0)",
            [chat],
            |row| row.get(0),
        )
        .map_err(crate::workspace::store::error)?;
    if active {
        Ok(())
    } else {
        Err(Failure::new(404, "chat_missing"))
    }
}

fn id(value: &Value, key: &str) -> Result<String, Failure> {
    canonical_id(&text(value, key, 80)?).map_err(Into::into)
}

fn text(value: &Value, key: &str, max: usize) -> Result<String, Failure> {
    let raw = value[key]
        .as_str()
        .ok_or_else(|| Failure::new(400, "bad_request"))?;
    crate::workspace::bounded(raw, max)
        .map(str::to_owned)
        .map_err(Into::into)
}

fn optional_text(value: &Value, key: &str, max: usize) -> Option<String> {
    value[key]
        .as_str()
        .map(|text| truncate_utf8(text, max).to_owned())
}

fn resolve(context: &Context, session: &AuthContext, value: &Value) -> Result<(), Failure> {
    require(session, Scope::Answer)?;
    let accept = value["accept"]
        .as_bool()
        .ok_or_else(|| Failure::new(400, "bad_request"))?;
    match value["kind"].as_str() {
        Some("managed_approval") => {
            let chat = id(value, "id")?;
            assert_active(&context.store, &chat)?;
            let approval = context.store.chat_snapshot(&chat)?["approval"].clone();
            let allowed = approval_action(
                &approval,
                chat,
                value,
                accept,
                context.risk.load(Ordering::Acquire),
            )?;
            context.service.command(&context.store, allowed)?;
        }
        Some("workflow_gate") => {
            workflow::command(
                &context.store,
                &context.service,
                workflow::Command::Resolve {
                    room: id(value, "room")?,
                    run: id(value, "id")?,
                    gate: text(value, "gate", 80)?,
                    approve: accept,
                    summary: optional_text(value, "answer", 4000),
                },
            )?;
        }
        Some("media_draft") => {
            require(session, Scope::Media)?;
            let job = id(value, "id")?;
            let action = if accept {
                media::Action::Approve { job }
            } else {
                media::Action::Cancel { job }
            };
            media::command(&context.store, action)?;
        }
        _ => return Err(Failure::new(400, "bad_request")),
    }
    Ok(())
}

fn protected(card: &Value) -> bool {
    card["high_risk"].as_bool().unwrap_or(true)
        || card["kind"] == "permissions"
        || crate::workspace::permissions::high_risk(card["description"].as_str().unwrap_or_default())
}

fn approval_action(
    card: &Value,
    chat: String,
    value: &Value,
    accept: bool,
    high_risk: bool,
) -> Result<managed::Action, Failure> {
    let token = text(value, "token", 100)?;
    if card["token"].as_str() != Some(&token) {
        return Err(Failure::new(409, "approval_changed"));
    }
    if accept && protected(card) && !high_risk {
        return Err(Failure::new(403, "desktop_approval_required"));
    }
    if accept && card["allow"] != true {
        return Err(Failure::new(403, "approval_denied"));
    }
    let reason = optional_text(value, "answer", 4000);
    Ok(match (card["kind"].as_str(), accept) {
        (Some("question"), true) => managed::Action::AnswerQuestion {
            chat,
            token,
            answers: json!({"text":text(value,"answer",4000)?}),
        },
        (Some("plan"), _) => managed::Action::DecidePlan {
            chat,
            token,
            accept,
            feedback: reason,
        },
        (Some("elicitation"), true) => managed::Action::AnswerElicitation {
            chat,
            token,
            action: "accept".into(),
            content: reason.map(|text| json!({"text":text})),
        },
        (Some("permissions"), true) => managed::Action::GrantPermissions {
            chat,
            token,
            permissions: card["permissions"].clone(),
            scope: "turn".into(),
        },
        _ => managed::Action::Approval {
            chat,
            token,
            accept,
            remember: None,
            reason,
        },
    })
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
