use serde_json::{json, Value};

pub fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({"name": name, "description": description, "inputSchema": input_schema})
}

pub(super) fn is_messaging_tool(name: &str) -> bool {
    matches!(name, "list_sessions" | "list_models" | "send_message" | "start_session" | "list_sent_messages")
}

pub(super) fn messaging_tools() -> Vec<Value> {
    vec![
        tool("list_sessions", "List observed Agent HUD sessions, their delivery capabilities, and folders offered for a new session.", json!({
            "type":"object", "properties":{}, "additionalProperties":false
        })),
        tool("list_models", "List model options from an installed client. Preserve its default model unless the user chooses a model.", json!({
            "type":"object", "properties":{"client":{"type":"string","enum":["codex","claude","antigravity","deepseek"]}}, "additionalProperties":false
        })),
        tool("send_message", "Send one complete message into another Agent HUD session using its native client. Queue handoffs and replies. Steer only when the user explicitly asks to correct a running turn. After an uncertain receipt check list_sent_messages before trying again.", json!({
            "type":"object", "properties":{
                "to":{"type":"string","description":"Recipient session id from list_sessions. Optional only for a reply."},
                "text":{"type":"string","minLength":1,"maxLength":40000},
                "delivery":{"type":"string","enum":["queue","steer"],"default":"queue"},
                "reply_to":{"type":"string","description":"An incoming Agent HUD message id."},
                "require_reply":{"type":"boolean","default":false},
                "request_id":{"type":"string","description":"Stable attempt id. Reuse it after an uncertain result."}
            }, "required":["text"], "additionalProperties":false
        })),
        tool("start_session", "Start a separate native session with one prompt. Use a folder offered by list_sessions, the sender's offered folder by default, or an empty folder value for an isolated task folder.", json!({
            "type":"object", "properties":{
                "client":{"type":"string","enum":["codex","claude","antigravity","deepseek"]},
                "text":{"type":"string","minLength":1,"maxLength":40000},
                "folder":{"type":"string"}, "model":{"type":"string"},
                "require_reply":{"type":"boolean","default":false},
                "request_id":{"type":"string","description":"Stable attempt id. Reuse it after an uncertain result."}
            }, "required":["client","text"], "additionalProperties":false
        })),
        tool("list_sent_messages", "List this session's recent Agent HUD delivery receipts. Receipts contain message metadata only.", json!({
            "type":"object", "properties":{
                "limit":{"type":"integer","minimum":1,"maximum":50,"default":20},
                "since":{"type":"integer","description":"Optional Unix timestamp in milliseconds."}
            }, "additionalProperties":false
        })),
    ]
}
