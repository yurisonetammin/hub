use hud_core::AgentKind;
use hud_platform_win::jump_back::{snapshot_processes, ProcessEntry};
use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub(super) fn hook_caller(pid: u32) -> Option<ProcessEntry> {
    let processes = snapshot_processes();
    let mut current = processes
        .iter()
        .find(|process| process.pid == pid)?
        .parent_pid;
    let immediate_parent = current;
    for _ in 0..8 {
        let Some(process) = processes.iter().find(|process| process.pid == current) else {
            break;
        };
        let name = process.name.to_ascii_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        if !matches!(
            name,
            "cmd" | "powershell" | "pwsh" | "bash" | "sh" | "zsh" | "fish" | "dash"
        ) {
            return Some(process.clone());
        }
        current = process.parent_pid;
    }
    processes
        .into_iter()
        .find(|process| process.pid == immediate_parent)
}

pub(super) fn is_imported_claude_hook(
    agent: AgentKind,
    payload: &Value,
    caller: Option<&ProcessEntry>,
) -> bool {
    if agent != AgentKind::ClaudeCode {
        return false;
    }
    if caller.is_some_and(|p| {
        p.name.eq_ignore_ascii_case("devin") || p.name.eq_ignore_ascii_case("devin.exe")
    }) {
        return true;
    }
    payload["transcript_path"].is_null()
        && (payload["workspace_roots"].is_array()
            || ["TRAE_PROJECT_DIR", "DEVIN_PROJECT_DIR"]
                .iter()
                .any(|key| std::env::var_os(key).is_some_and(|value| !value.is_empty())))
}

pub(super) fn codex_user_reviewer(payload: &Value) -> bool {
    let Some(turn_id) = payload["turn_id"].as_str().filter(|id| !id.is_empty()) else {
        return false;
    };
    if let Some(reviewer) = payload.get("approvals_reviewer") {
        return reviewer == "user";
    }
    let Some(tail) = transcript_tail(payload) else {
        return false;
    };
    std::str::from_utf8(&tail)
        .ok()
        .into_iter()
        .flat_map(|tail| tail.lines().rev())
        .filter(|line| line.contains("\"turn_context\""))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line["type"] == "turn_context" && line["payload"]["turn_id"] == turn_id)
        .is_some_and(|line| line["payload"]["approvals_reviewer"] == "user")
}

pub(super) fn reply_preview(agent: AgentKind, event: &str, payload: &Value) -> Option<String> {
    if !matches!(event, "Stop" | "stop" | "agentStop" | "SessionEnd") {
        return None;
    }
    let inline = [
        "last_assistant_message",
        "lastAssistantMessage",
        "message",
        "text",
    ]
    .into_iter()
    .filter_map(|key| payload[key].as_str())
    .map(str::trim)
    .find(|text| !text.is_empty());
    if let Some(text) = inline {
        return Some(text.chars().take(2_000).collect());
    }
    if agent != AgentKind::ClaudeCode && agent != AgentKind::Codex {
        return None;
    }
    let tail = transcript_tail(payload)?;
    let record = std::str::from_utf8(&tail)
        .ok()?
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok());
    for line in record {
        if line["type"] == "user" && line["message"]["content"].as_str().is_some()
            || line["type"] == "event_msg" && line["payload"]["type"] == "user_message"
        {
            break;
        }
        let text = match agent {
            AgentKind::ClaudeCode if line["type"] == "assistant" => line["message"]["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|part| part["type"] == "text")
                .filter_map(|part| part["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            AgentKind::Codex
                if line["type"] == "event_msg"
                    && line["payload"]["type"] == "agent_message"
                    && line["payload"]["phase"] != "commentary" =>
            {
                line["payload"]["message"].as_str().unwrap_or("").to_owned()
            }
            _ => continue,
        };
        if !text.trim().is_empty() {
            return Some(text.trim().chars().take(2_000).collect());
        }
    }
    None
}

fn transcript_tail(payload: &Value) -> Option<Vec<u8>> {
    const MAX_BYTES: u64 = 8 * 1024 * 1024;
    let path = Path::new(
        payload["transcript_path"]
            .as_str()
            .or_else(|| payload["transcriptPath"].as_str())?,
    );
    if path.extension()?.to_str()? != "jsonl" || !path.is_absolute() {
        return None;
    }
    if path.to_str()?.starts_with(r"\\") {
        return None;
    }
    let metadata = path.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let start = metadata.len().saturating_sub(MAX_BYTES);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES).read_to_end(&mut bytes).ok()?;
    if start > 0 {
        bytes.drain(..=bytes.iter().position(|byte| *byte == b'\n')?);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn imported_claude_callbacks_are_ignored_without_hiding_real_claude() {
        let payload = json!({"workspace_roots": ["C:/project"]});
        assert!(is_imported_claude_hook(
            AgentKind::ClaudeCode,
            &payload,
            None
        ));
        let payload = json!({"workspace_roots": ["C:/project"], "transcript_path": "local.jsonl"});
        assert!(!is_imported_claude_hook(
            AgentKind::ClaudeCode,
            &payload,
            None
        ));
    }

    #[test]
    fn only_explicit_user_reviewer_for_a_turn_can_hold_codex() {
        assert!(!codex_user_reviewer(&json!({"approvals_reviewer":"user"})));
        assert!(!codex_user_reviewer(
            &json!({"turn_id":"a","approval_policy":"on-request"})
        ));
        assert!(!codex_user_reviewer(
            &json!({"turn_id":"a","approvals_reviewer":"auto"})
        ));
        assert!(codex_user_reviewer(
            &json!({"turn_id":"a","approvals_reviewer":"user"})
        ));
    }

    #[test]
    fn preview_is_taken_only_from_stop_payloads() {
        let payload = json!({"last_assistant_message": "  Finished.\nDetails.  "});
        assert_eq!(
            reply_preview(AgentKind::ClaudeCode, "Stop", &payload).as_deref(),
            Some("Finished.\nDetails.")
        );
        assert_eq!(
            reply_preview(AgentKind::ClaudeCode, "PreToolUse", &payload),
            None
        );
    }
}
