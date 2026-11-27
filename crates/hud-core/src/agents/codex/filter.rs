//! Codex 7-class system-injected context filter and user prompt extraction.
use serde_json::Value;

/// The 7 classes of system-injected user-role context blocks in Codex rollouts
/// without `content_item_kinds` metadata (1:1 with `agenthub/codex/transcript.rs`).
pub const CONTEXT_OPENINGS: [&str; 7] = [
    "<environment_context>",
    "# AGENTS.md instructions",
    "<user_instructions>",
    "<turn_aborted>",
    "<external_codex_apps_open_page>",
    "<recommended_plugins>",
    "<skill>",
];

/// Returns `true` if a Codex `response_item` message holds the user's own words
/// rather than one of the 7 classes of client-injected system context.
pub fn is_user_words(value: &Value) -> bool {
    let payload = &value["payload"];
    if value["type"] != "response_item" || payload["type"] != "message" {
        return true;
    }
    let kinds = &payload["internal_chat_message_metadata_passthrough"]["content_item_kinds"];
    if let Some(arr) = kinds.as_array().filter(|a| !a.is_empty()) {
        return arr
            .iter()
            .filter_map(Value::as_str)
            .any(|k| k.starts_with("user."));
    }
    let text = payload["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["type"] == "input_text")
        .filter_map(|part| part["text"].as_str())
        .collect::<String>();
    is_real_user_text(&text)
}

/// Checks whether raw user text is a genuine prompt rather than a system-injected
/// context wrapper.
pub fn is_real_user_text(raw: &str) -> bool {
    let trimmed = raw.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    !CONTEXT_OPENINGS
        .iter()
        .any(|opening| trimmed.starts_with(opening))
}

/// Extracts a clean user prompt title candidate from a Codex rollout line.
pub fn extract_user_prompt(value: &Value) -> Option<String> {
    let payload = &value["payload"];
    match value["type"].as_str()? {
        "event_msg" if payload["type"] == "user_message" => payload["message"]
            .as_str()
            .filter(|t| is_real_user_text(t))
            .and_then(clean_title_snippet),
        "event_msg"
            if payload["type"] == "item_completed"
                && payload["item"]["type"] == "UserMessage" =>
        {
            payload["item"]["content"]
                .as_array()?
                .iter()
                .filter(|p| p["type"] == "text")
                .filter_map(|p| p["text"].as_str())
                .find(|t| is_real_user_text(t))
                .and_then(clean_title_snippet)
        }
        "response_item" if payload["type"] == "message" && payload["role"] == "user" => {
            if !is_user_words(value) {
                return None;
            }
            let text = payload["content"]
                .as_array()?
                .iter()
                .filter(|p| p["type"] == "input_text")
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            is_real_user_text(&text)
                .then(|| clean_title_snippet(&text))
                .flatten()
        }
        _ => None,
    }
}

fn clean_title_snippet(raw: &str) -> Option<String> {
    let first_line = raw.lines().map(str::trim).find(|line| !line.is_empty())?;
    let collapsed: String = first_line.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    Some(collapsed.chars().take(80).collect())
}
