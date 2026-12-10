use super::{bounded, canonical_id, media, CallContext, McpHost, Workspace};
use crate::mcp::tool;
use serde::Deserialize;
use serde_json::{json, Value};

pub(crate) const REPORT: &str = "workspace_report_result";
const LIST: &str = "workspace_list_bots";
const ASSIGN: &str = "workspace_assign_task";
const GET: &str = "workspace_get_task";
const DRAFT_MEDIA: &str = "workspace_draft_media";
const LIST_MEDIA: &str = "workspace_list_media";

pub(crate) fn is_tool(name: &str) -> bool {
    matches!(name, REPORT | LIST | ASSIGN | GET | DRAFT_MEDIA | LIST_MEDIA) || super::tools_ext::is_tool(name)
}

impl Workspace {
    pub fn tools(&self) -> Vec<Value> {
        if self.store().is_err() {
            return Vec::new();
        }
        let task_key = json!({"type":"object","additionalProperties":false,"required":["task_id"],
            "properties":{"task_id":{"type":"string"}}});
        vec![
            tool(LIST,"List the bots you can delegate to in the group of your current workbench task.",task_key.clone()),
            tool(GET,"Read your workbench task and its delegated results. Use the assignment's task id.",task_key.clone()),
            tool(LIST_MEDIA,"List media drafts and generated assets in the project of your active workbench task.",task_key),
            tool(DRAFT_MEDIA,"Propose image or video generation inside your current workbench project. The draft waits for human confirmation and incurs no charge when proposed. Choose a completed project image as the optional opening frame for a video.",json!({
                "type":"object","additionalProperties":false,"required":["task_id","media","prompt","aspect"],
                "properties":{"task_id":{"type":"string"},"media":{"enum":["image","video"]},"prompt":{"type":"string","minLength":1,"maxLength":10000},
                    "aspect":{"enum":["16:9","9:16","1:1"]},"source_image_id":{"type":"string"}}
            })),
            tool(ASSIGN,"Create a child task for another member of your current workbench group. Generate a UUID for request_id and reuse it on retry. Acknowledge this tool's result and end your current turn if waiting for children. The workbench sends their results back later.",json!({
                "type":"object","additionalProperties":false,"required":["task_id","member_id","prompt","request_id"],
                "properties":{"task_id":{"type":"string"},"member_id":{"type":"string"},
                    "prompt":{"type":"string","minLength":1,"maxLength":20000},"request_id":{"type":"string"}}
            })),
            tool(REPORT,"Report the outcome of an Agent HUD workbench task assigned to this exact conversation. Use needs_input for a specific human decision. Report completed once its delegated tasks have settled.",json!({
                "type":"object","additionalProperties":false,"required":["task_id","status","summary"],
                "properties":{"task_id":{"type":"string"},"status":{"enum":["completed","failed","needs_input"]},
                    "summary":{"type":"string","minLength":1,"maxLength":24000}}
            })),
        ].into_iter().chain(super::tools_ext::definitions()).collect()
    }

    pub fn call(&self, host: &McpHost, name: &str, args: Value, context: &CallContext) -> Result<Value, String> {
        let store = self.store()?;
        let actor = if host.preferences().enabled {
            self.1.actor(store,context).map_or_else(||host.workspace_sender(context),Ok)?
        } else {
            return Err("Enable Agent messaging in Harness settings to use the workbench tools.".into());
        };
        match name {
            DRAFT_MEDIA => {
                let request: MediaDraft=read(args)?;
                let task=canonical_id(&request.task_id)?;
                let peers=store.peers(&task,&actor)?;
                let room=peers["roomId"].as_str().ok_or("The project room is unavailable.")?;
                let draft=media::draft(store,room,&request.media,&request.prompt,&request.aspect,request.source_image_id.as_deref(),Some(&task))?;
                Ok(json!({"draftId":draft,"state":"draft","requiresHumanApproval":true}))
            }
            LIST_MEDIA => {
                let request: TaskKey=read(args)?;
                let peers=store.peers(&canonical_id(&request.task_id)?,&actor)?;
                let room=peers["roomId"].as_str().ok_or("The project room is unavailable.")?;
                Ok(json!({"jobs":store.media_list(room)?}))
            }
            REPORT => {
                let report: Report = read(args)?;
                if !matches!(report.status.as_str(), "completed" | "failed" | "needs_input") {
                    return Err("Unknown workbench outcome.".into());
                }
                let task = canonical_id(&report.task_id)?;
                store.report(&task, &actor, &report.status, bounded(&report.summary, 24000)?)?;
                Ok(json!({"taskId":task,"status":report.status,"delivered":true}))
            }
            ASSIGN => {
                let request: Assignment = read(args)?;
                let parent = canonical_id(&request.task_id)?;
                let child = canonical_id(&request.request_id)?;
                let member = canonical_id(&request.member_id)?;
                store.delegate(&parent, &actor, &member, bounded(&request.prompt, 20000)?, &child)?;
                Ok(json!({"taskId":child,"parentTaskId":parent,"accepted":true}))
            }
            LIST | GET => {
                let key: TaskKey = read(args)?;
                let id = canonical_id(&key.task_id)?;
                if name == LIST {
                    store.peers(&id, &actor)
                } else {
                    store.task_for_actor(&id, &actor)
                }
            }
            name => super::tools_ext::call(store, &actor, name, args),
        }
    }
}

fn read<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, String> {
    serde_json::from_value(args).map_err(|error| error.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskKey {
    task_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MediaDraft {
    task_id:String,
    media:String,
    prompt:String,
    aspect:String,
    source_image_id:Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    task_id: String,
    status: String,
    summary: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    task_id: String,
    member_id: String,
    prompt: String,
    request_id: String,
}
