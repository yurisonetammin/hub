use hud_core::lan::auth::{AuthContext, Scope};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;

use super::{api::Failure, http::Request, server::Context};
use crate::workspace::{canonical_id, files, managed, memory::truncate_utf8, timeline};

fn require(session: &AuthContext, scope: Scope) -> Result<(), Failure> {
    session.allows(scope).map_err(|_| Failure::new(403, "scope_denied"))
}

pub(super) fn snapshot(context: &Context, room: Option<&str>, chat: Option<&str>) -> Result<Value, String> {
    let sequence = context.bus.current();
    let room = room.map(canonical_id).transpose()?;
    let snap = context.store.snapshot(room.as_deref())?;
    let sidebar = context.store.sidebar_projects()?;
    let projects = sidebar["projects"].as_array().cloned().unwrap_or_default();
    let selected = snap["room"].as_str();
    let chats = selected
        .map(|id| context.store.chats(id))
        .transpose()?
        .unwrap_or_default()
        .into_iter()
        .map(|row| json!({
            "id": row["id"], "name": row["name"], "engine": row["engine"],
            "status": row["status"], "pending": row["status"] == "approval"
        }))
        .collect::<Vec<_>>();
    let tasks = snap["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["kind"] == "task")
        .map(|item| json!({
            "id": item["id"], "bot": item["bot"], "status": item["status"],
            "text": truncate_utf8(item["text"].as_str().unwrap_or(""), 240),
            "result": item["result"].as_str().map(|s| truncate_utf8(s, 300)),
            "at": item["at"]
        }))
        .collect::<Vec<_>>();
    let quota_rings = context
        .hud
        .as_ref()
        .map(crate::workspace::budget::quota_rings)
        .unwrap_or_else(|| json!([]));
    let mut result = json!({
        "hostname": sidebar["hostname"],
        "projects": projects,
        "room": selected,
        "chats": chats,
        "tasks": tasks,
        "quotaRings": quota_rings,
        "seq": sequence,
        "epoch": context.epoch,
    });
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
            .map(|msg| json!({
                "key": msg["key"], "role": msg["role"], "kind": msg["kind"],
                "text": truncate_utf8(msg["text"].as_str().unwrap_or(""), 24000)
            }))
            .collect::<Vec<_>>();
        result["chat"] = json!({
            "id": chat,
            "name": row["name"],
            "engine": row["engine"],
            "status": row["status"],
            "model": row["model"],
            "reasoning": row["reasoning"],
            "sandbox": row["sandbox"],
            "approvalPolicy": row["approvalPolicy"],
            "approval": row["approval"],
            "messages": messages,
        });
    }
    Ok(result)
}

pub(super) fn get_timeline(context: &Context, session: &AuthContext, request: &Request) -> Result<Value, Failure> {
    require(session, Scope::Timeline)?;
    let room = request.query("room").map(|v| canonical_id(&v)).transpose()?;
    let chat = request.query("chat").map(|v| canonical_id(&v)).transpose()?;
    timeline::build(&context.store, room.as_deref(), chat.as_deref()).map_err(Into::into)
}

pub(super) fn get_files(context: &Context, session: &AuthContext, request: &Request) -> Result<Value, Failure> {
    require(session, Scope::Files)?;
    let raw_room = request.query("room").ok_or_else(|| Failure::new(400, "bad_request"))?;
    let room = canonical_id(&raw_room)?;
    if let Some(path) = request.query("path").filter(|value| !value.is_empty()) {
        if let Some(kind) = request.query("op").filter(|v| v == "read") {
            let _ = kind;
            return files::command(&context.store, files::Action::Read { room, path }).map_err(Into::into);
        }
        return files::command(&context.store, files::Action::Tree { room, path }).map_err(Into::into);
    }
    files::command(&context.store, files::Action::Tree { room, path: String::new() }).map_err(Into::into)
}

pub(super) fn update_prefs(
    context: &Context,
    session: &AuthContext,
    chat: String,
    value: &Value,
) -> Result<(), Failure> {
    require(session, Scope::Send)?;
    let sandbox = value["sandbox"].as_str().map(str::to_owned);
    if sandbox.as_deref() == Some("danger-full-access") && !context.risk.load(Ordering::Acquire) {
        return Err(Failure::new(403, "desktop_approval_required"));
    }
    context.service.command(
        &context.store,
        managed::Action::UpdatePrefs {
            chat,
            model: value["model"].as_str().map(str::to_owned),
            reasoning: value["reasoning"].as_str().map(str::to_owned),
            sandbox,
            approval: value["approval"].as_str().map(str::to_owned),
        },
    )?;
    Ok(())
}
