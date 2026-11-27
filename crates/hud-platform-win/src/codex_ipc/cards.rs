use super::thread_state::turns;
use hud_core::{ApprovalDecision, ApprovalInteraction};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

mod question;
use question::question_cards;

const ELICITATION_METHOD: &str = "thread-follower-submit-mcp-server-elicitation-response";
const QUESTION_METHOD: &str = "thread-follower-steer-turn";

#[derive(Debug)]
enum ReplyKind {
    Permission {
        request_id: Value,
        session_scope: bool,
        session_only: bool,
    },
    Question {
        key: String,
        title: String,
        turn_id: String,
    },
}

#[derive(Debug)]
pub(super) struct PendingCard {
    pub key: String,
    pub tool_name: String,
    pub summary: String,
    pub input: Value,
    pub interaction: ApprovalInteraction,
    reply: ReplyKind,
}

pub(super) struct NativeReply {
    pub frame: Value,
    owner: String,
    method: &'static str,
    turn_id: Option<String>,
}

impl NativeReply {
    pub fn classify(&self, message: &Value) -> hud_core::NativeReceiptState {
        use hud_core::NativeReceiptState::*;
        if message["resultType"] == "error" {
            return match message["error"].as_str() {
                None | Some("request-timeout" | "server-closed" | "client-disconnected") => {
                    Uncertain
                }
                Some(_) => Failed,
            };
        }
        if message["resultType"] != "success"
            || message["handledByClientId"] != self.owner
            || message["result"]["method"] != self.method
        {
            return Uncertain;
        }
        let result = &message["result"]["result"];
        if match self.turn_id.as_ref() {
            Some(turn) => result["result"]["turnId"] == *turn,
            None => result["ok"] == true,
        } {
            Confirmed
        } else {
            Uncertain
        }
    }
}

impl PendingCard {
    pub fn allows_session_rule(&self) -> bool {
        matches!(
            self.reply,
            ReplyKind::Permission {
                session_scope: true,
                ..
            }
        )
    }

    pub fn reply(
        &self,
        client: &str,
        thread: &str,
        owner: &str,
        cwd: Option<&str>,
        decision: ApprovalDecision,
    ) -> Option<NativeReply> {
        let (method, params, turn_id) = match (&self.reply, decision) {
            (
                ReplyKind::Permission {
                    request_id,
                    session_scope,
                    session_only,
                },
                decision,
            ) => {
                let response = match decision {
                    ApprovalDecision::AllowOnce if *session_only => {
                        json!({"action":"accept","content":{},"_meta":{"persist":"session"}})
                    }
                    ApprovalDecision::AllowOnce => {
                        json!({"action":"accept","content":{},"_meta":null})
                    }
                    ApprovalDecision::AlwaysAllowSession if *session_scope => {
                        json!({"action":"accept","content":{},"_meta":{"persist":"session"}})
                    }
                    ApprovalDecision::Deny { .. } => {
                        json!({"action":"decline","content":null,"_meta":null})
                    }
                    _ => return None,
                };
                (
                    ELICITATION_METHOD,
                    json!({"conversationId":thread,"requestId":request_id,"response":response}),
                    None,
                )
            }
            (
                ReplyKind::Question {
                    key,
                    title,
                    turn_id,
                },
                ApprovalDecision::Answer { answers },
            ) => {
                let answer = answers.get(key)?.text();
                let body = json!([{"questionItemId":key,"question":title,"answer":answer}]);
                let text = format!("<send_user_message_question_reply>\n{body}\n</send_user_message_question_reply>");
                let id = Uuid::new_v4().to_string();
                let now_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .ok()?
                    .as_millis() as u64;
                let mut restore = json!({
                    "id":id, "text":text, "createdAt":now_ms,
                    "context":{"prompt":text,"turnTrigger":"send_user_message_async_question",
                        "addedFiles":[],"fileAttachments":[],"ideContext":null,"imageAttachments":[]}
                });
                if let Some(cwd) = cwd {
                    restore["cwd"] = json!(cwd);
                    restore["context"]["workspaceRoots"] = json!([cwd]);
                }
                let params = json!({"conversationId":thread,"clientUserMessageId":id,
                    "input":[{"type":"text","text":text,"text_elements":[]}],
                    "attachments":[],"restoreMessage":restore
                });
                (QUESTION_METHOD, params, Some(turn_id.to_owned()))
            }
            _ => return None,
        };
        Some(NativeReply {
            frame: json!({
                "type":"request", "requestId":Uuid::new_v4().to_string(), "version":1,
                "sourceClientId":client,"targetClientId":owner,
                "method":method,"timeoutMs":5000,"params":params
            }),
            owner: owner.to_owned(),
            method,
            turn_id,
        })
    }
}

pub(super) fn extract_cards(state: &Value, thread: &str) -> Option<Vec<PendingCard>> {
    let turns = turns(state)?;
    let mut cards: Vec<_> = state
        .get("requests")?
        .as_array()?
        .iter()
        .filter_map(|wire| permission_card(wire, state, &turns, thread))
        .collect();
    if let Some(turn) = turns.last().filter(|turn| turn["status"] == "inProgress") {
        cards.extend(question_cards(turn));
    }
    Some(cards)
}

fn permission_card(
    wire: &Value,
    state: &Value,
    turns: &[&Value],
    thread: &str,
) -> Option<PendingCard> {
    let request_id = &wire["id"];
    let params = &wire["params"];
    let meta = &params["_meta"];
    if wire["method"] != "mcpServer/elicitation/request"
        || wire["completed"] == true
        || params["threadId"] != thread
        || params["mode"] != "form"
        || meta["codex_approval_kind"] != "mcp_tool_call"
        || !(nonempty(request_id).is_some() || request_id.is_i64() || request_id.is_u64())
    {
        return None;
    }
    let scopes = match &meta["persist"] {
        Value::Null => &[][..],
        Value::String(_) => std::slice::from_ref(&meta["persist"]),
        Value::Array(scopes) => scopes.as_slice(),
        _ => return None,
    };
    if scopes
        .iter()
        .any(|scope| !matches!(scope.as_str(), Some("session" | "always")))
    {
        return None;
    }
    let session_scope = scopes.iter().any(|scope| scope == "session");
    let (tool, summary) = match meta["connector_id"].as_str()? {
        "computer-use" if session_scope => {
            let app = nonempty(&meta["tool_params"]["app"])?;
            ("computer_use_app", format!("Allow Codex to use {app}?"))
        }
        "browser-use" => {
            let turn = nonempty(&params["turnId"])
                .and_then(|id| turns.iter().rev().find(|turn| turn["turnId"] == id));
            let config = turn.map_or(&state["currentPermissions"], |turn| &turn["params"]);
            if config["approvalsReviewer"] != "user" {
                return None;
            }
            let tool = nonempty(&meta["tool_name"]).unwrap_or("browser");
            if matches!(
                tool,
                "access_browser_origin" | "access_browser_origin_with_raw_cdp"
            ) && config["approvalPolicy"] == "never"
                && config["sandboxPolicy"]["type"] == "dangerFullAccess"
            {
                return None;
            }
            let origin =
                nonempty(&meta["origin"]).or_else(|| nonempty(&meta["tool_params"]["origin"]));
            let summary = nonempty(&params["message"])
                .map(str::to_owned)
                .or_else(|| origin.map(|origin| format!("Allow Codex to access {origin}?")))?;
            (tool, summary)
        }
        _ => return None,
    };
    Some(PendingCard {
        key: format!(
            "permission:{request_id}:{:x}",
            Sha256::digest(wire.to_string())
        ),
        tool_name: tool.to_owned(),
        summary,
        input: params.clone(),
        interaction: ApprovalInteraction::Tool,
        reply: ReplyKind::Permission {
            request_id: request_id.clone(),
            session_scope,
            session_only: tool == "computer_use_app",
        },
    })
}

fn nonempty(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.trim().is_empty())
}
