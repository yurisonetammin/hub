//! Agent-hook IPC request/response contracts. Split from `protocol.rs`
//! for size.
use serde::{Deserialize, Serialize};

use super::{AgentKind, ApprovalDecision, SessionSource, SessionStatus};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcRequest {
    LifecycleEvent {
        agent: AgentKind,
        session_id: String,
        event_name: String,
        cwd: Option<String>,
        pid: Option<u32>,
        title_hint: Option<String>,
        tool_name: Option<String>,
        summary: Option<String>,
        #[serde(default)]
        reply_preview: Option<String>,
        status_hint: Option<SessionStatus>,
        source: Option<SessionSource>,
    },
    RequestApproval {
        agent: AgentKind,
        session_id: String,
        cwd: Option<String>,
        pid: Option<u32>,
        title_hint: Option<String>,
        tool_name: String,
        summary: String,
        raw_args: serde_json::Value,
        timeout_secs: Option<u64>,
    },
    Ping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcResponse {
    Ack,
    ApprovalResult { decision: ApprovalDecision },
    Pong { version: String },
}
