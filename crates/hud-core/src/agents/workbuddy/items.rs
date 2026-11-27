//! CodeBuddy & WorkBuddy transcript line item interpreter.
//! Handles unwrapped `message`, `function_call`, `function_call_result`, and `reasoning`
//! lines, stripping `<system-reminder>` wrappers and unwrapping `<user_query>` tags.
use serde_json::Value;

const STOP_HOOK_FEEDBACK: &str = "Stop hook feedback:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuddyLineItem {
    UserPrompt { text: String, is_prompt: bool },
    AssistantText { text: String, completed: bool },
    ToolCall { call_id: Option<String>, name: String },
    ToolResult { call_id: Option<String>, name: Option<String> },
    Reasoning,
    Other,
}

pub fn interpret_line(value: &Value) -> BuddyLineItem {
    match value["type"].as_str() {
        Some("message") => match value["role"].as_str() {
            Some("user") => match extract_user_words(value) {
                Some((text, is_prompt)) => BuddyLineItem::UserPrompt { text, is_prompt },
                None => BuddyLineItem::Other,
            },
            Some("assistant") => {
                let text = content_parts(&value["content"]);
                let completed = value["status"].is_null() || value["status"] == "completed";
                if text.trim().is_empty() && !completed {
                    BuddyLineItem::Other
                } else {
                    BuddyLineItem::AssistantText { text, completed }
                }
            }
            _ => BuddyLineItem::Other,
        },
        Some("function_call") => {
            let name = value["name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("tool")
                .to_owned();
            let call_id = value["callId"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            BuddyLineItem::ToolCall { call_id, name }
        }
        Some("function_call_result") => {
            let call_id = value["callId"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let name = value["name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            BuddyLineItem::ToolResult { call_id, name }
        }
        Some("reasoning") => {
            let has_thought = [&value["rawContent"], &value["content"]]
                .into_iter()
                .map(content_parts)
                .any(|t| !t.trim().is_empty());
            if has_thought {
                BuddyLineItem::Reasoning
            } else {
                BuddyLineItem::Other
            }
        }
        _ => BuddyLineItem::Other,
    }
}

/// Concatenates message text from either a string or an array of `{text}` parts.
pub fn content_parts(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part.as_str().or_else(|| part["text"].as_str()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Extracts clean user prompt text and whether it is a user-authored prompt,
/// mirroring WorkBuddy's `stripPromptContextXml` / `isSystemInternalMessage`.
pub fn extract_user_words(value: &Value) -> Option<(String, bool)> {
    let raw = content_parts(&value["content"]);
    let words = unwrap_tag(
        &without_tag(&raw, "<system-reminder", "</system-reminder>"),
        "<user_query>",
        "</user_query>",
    );
    let words = words.trim();
    if let Some(feedback) = words.strip_prefix(STOP_HOOK_FEEDBACK) {
        let feedback = feedback.trim_start_matches(['\r', '\n']);
        let body = feedback
            .strip_prefix('[')
            .and_then(|rest| rest.split_once("]:"))
            .map_or(feedback, |(_, after)| after)
            .trim();
        return (!body.is_empty()).then(|| (body.to_owned(), true));
    }
    if words.is_empty()
        || (raw.trim_start().starts_with("<system-reminder") && !raw.contains("<user_query>"))
    {
        return None;
    }
    Some((words.to_owned(), value["providerData"]["isMeta"] != true))
}

/// Validates a candidate session title (rejecting placeholder or image-blob titles).
pub fn clean_title(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || matches!(trimmed, "(No content)" | "/compact")
        || trimmed.starts_with("data:image/")
        || trimmed.starts_with("<image_local_path>")
    {
        return None;
    }
    let single_line = trimmed
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())?;
    Some(single_line.chars().take(80).collect())
}

fn without_tag(text: &str, open: &str, close: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(open) {
        let after = &rest[start + open.len()..];
        let named = after.starts_with(|c: char| c == '>' || c.is_whitespace());
        let Some(end) = after.find(close).filter(|_| named) else {
            kept.push_str(&rest[..start + open.len()]);
            rest = after;
            continue;
        };
        kept.push_str(&rest[..start]);
        rest = after[end + close.len()..].trim_start();
    }
    kept.push_str(rest);
    kept
}

fn unwrap_tag(text: &str, open: &str, close: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(open) {
        let inside = &rest[start + open.len()..];
        let Some(end) = inside.find(close) else {
            break;
        };
        kept.push_str(&rest[..start]);
        kept.push_str(&inside[..end]);
        rest = &inside[end + close.len()..];
    }
    kept.push_str(rest);
    kept
}

pub fn non_empty(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.trim().is_empty())
}

pub fn detect_client_surface(v: &Value) -> Option<String> {
    let raw = non_empty(&v["providerData"]["agent"])
        .or_else(|| non_empty(&v["clientSurface"]))
        .or_else(|| non_empty(&v["surface"]))?;
    let lower = raw.to_ascii_lowercase();
    if lower.contains("cli") {
        Some("CLI".to_owned())
    } else if lower.contains("desktop") || lower.contains("electron") {
        Some("Desktop".to_owned())
    } else if lower.contains("ide") || lower.contains("vscode") || lower.contains("extension") {
        Some("IDE".to_owned())
    } else {
        Some(raw.to_owned())
    }
}
