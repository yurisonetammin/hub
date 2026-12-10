//! Extra workbench tools: shared notes, project memory, and media export.

use serde::Deserialize;
use serde_json::{json, Value};

use crate::mcp::tool;
use super::{memory, store::Store};

pub fn is_tool(name: &str) -> bool {
    matches!(name, READ | NOTE | SEARCH | READ_FILE | PROPOSE | EXPORT)
}

pub fn definitions() -> Vec<Value> {
    let task = json!({"type":"object","additionalProperties":false,"required":["task_id"],"properties":{"task_id":{"type":"string"}}});
    vec![
        tool(READ, "Read the room blackboard, recent messages, and finished task summaries.", task.clone()),
        tool(NOTE, "Create or update a shared room note. Pass expected_updated_at to avoid overwriting a teammate.", json!({"type":"object","additionalProperties":false,"required":["task_id","key","title","content"],"properties":{"task_id":{"type":"string"},"key":{"type":"string"},"title":{"type":"string"},"content":{"type":"string"},"expected_updated_at":{"type":"integer"}}})),
        tool(SEARCH, "Search project memory titles.", task.clone()),
        tool(READ_FILE, "Read one project memory file.", json!({"type":"object","additionalProperties":false,"required":["task_id","path"],"properties":{"task_id":{"type":"string"},"path":{"type":"string"}}})),
        tool(PROPOSE, "Propose a memory update. A person approves it before it is saved.", json!({"type":"object","additionalProperties":false,"required":["task_id","file","title","content"],"properties":{"task_id":{"type":"string"},"file":{"type":"string"},"title":{"type":"string"},"content":{"type":"string"}}})),
        tool(EXPORT, "Copy a completed media file into the project. The path must stay inside the checkout.", json!({"type":"object","additionalProperties":false,"required":["task_id","job_id","relative_path"],"properties":{"task_id":{"type":"string"},"job_id":{"type":"string"},"relative_path":{"type":"string"}}})),
    ]
}

pub fn call(store: &Store, actor: &str, name: &str, args: Value) -> Result<Value, String> {
    let room = room_of(store, actor, args.get("task_id").and_then(Value::as_str).unwrap_or_default())?;
    match name {
        READ => Ok(json!({ "notes": store.notes(&room)?, "room": room })),
        NOTE => {
            let request: Note = serde_json::from_value(args).map_err(|error| error.to_string())?;
            store.upsert_note(&room, &request.key, &request.title, &request.content, actor, request.expected_updated_at)?;
            store.emit(super::events::WorkspaceEvent::RoomChanged { seq: 0, room: room.clone() });
            Ok(json!({ "saved": true }))
        }
        SEARCH | READ_FILE | PROPOSE => memory_call(store, &room, actor, name, args),
        EXPORT => export_media(store, &room, args),
        _ => Err("Unknown workbench tool.".into()),
    }
}

fn room_of(store: &Store, actor: &str, task: &str) -> Result<String, String> {
    let peers = store.peers(task, actor)?;
    peers["roomId"].as_str().map(str::to_owned).ok_or_else(|| "The project room is unavailable.".into())
}

fn memory_call(store: &Store, room: &str, actor: &str, name: &str, args: Value) -> Result<Value, String> {
    let project = store.project_of_room(room)?;
    let root = std::path::PathBuf::from(store.root(room)?);
    match name {
        SEARCH => Ok(json!({ "files": ["core.md", "topics"] })),
        READ_FILE => {
            let path = args["path"].as_str().unwrap_or("core.md");
            let file = memory::memory_file(&root, path)?;
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            Ok(json!({ "path": path, "text": memory::truncate_utf8(&text, 8000) }))
        }
        PROPOSE => {
            let file = args["file"].as_str().unwrap_or("topics/note.md");
            memory::memory_file(&root, file)?;
            let id = store.propose_memory(&project, file, args["title"].as_str().unwrap_or("Memory"), args["content"].as_str().unwrap_or(""), Some(actor))?;
            Ok(json!({ "proposal": id, "status": "pending" }))
        }
        _ => Err("Unknown memory tool.".into()),
    }
}

fn export_media(store: &Store, room: &str, args: Value) -> Result<Value, String> {
    let job = args["job_id"].as_str().ok_or("Choose a completed media job.")?;
    let relative = args["relative_path"].as_str().ok_or("Choose a project path.")?;
    let root = std::path::PathBuf::from(store.root(room)?);
    let target = super::media::local_ref::export_target(&root, relative)?;
    let (source, _) = store.media_asset(job)?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::copy(&source, &target).map_err(|error| error.to_string())?;
    Ok(json!({ "path": relative, "copied": true }))
}

#[derive(Deserialize)]
struct Note {
    key: String,
    title: String,
    content: String,
    #[serde(default)]
    expected_updated_at: Option<i64>,
}

const READ: &str = "workspace_read_room_context";
const NOTE: &str = "workspace_update_note";
const SEARCH: &str = "workspace_memory_search";
const READ_FILE: &str = "workspace_memory_read";
const PROPOSE: &str = "workspace_memory_propose";
const EXPORT: &str = "workspace_export_media";
