use super::parser::parse_chat_value;
use super::scan_gemini_dir;
use crate::agents::types::TrackerState;
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::json;
use std::fs;
use tempfile::TempDir;

const NOW: i64 = 1_795_687_260_000;

#[test]
fn gemini_cli_parses_chat_json_tokens_tools_and_dedupes_incremental_growth() {
    let dir = TempDir::new().unwrap();
    let gemini_dir = dir.path().join(".gemini");
    let proj_hash_dir = gemini_dir.join("tmp").join("a1b2c3d4e5f6");
    let chats_dir = proj_hash_dir.join("chats");
    fs::create_dir_all(&chats_dir).unwrap();
    fs::write(proj_hash_dir.join(".project_root"), "E:/workspace/agent-hud\n").unwrap();

    let chat_file = chats_dir.join("session-2026-11-26-abc123.json");
    let initial = json!({
        "sessionId": "gem-sess-001",
        "projectHash": "a1b2c3d4e5f6",
        "startTime": "2026-11-26T10:00:00.000Z",
        "lastUpdated": "2026-11-26T10:00:12.000Z",
        "summary": "Implement Gemini CLI parser",
        "messages": [
            {
                "id": "u-1",
                "timestamp": "2026-11-26T10:00:00.000Z",
                "type": "user",
                "content": "Parse real Gemini CLI session JSON files"
            },
            {
                "id": "g-1",
                "timestamp": "2026-11-26T10:00:12.000Z",
                "type": "gemini",
                "model": "gemini-2.5-pro",
                "content": "Reading files now.",
                "toolCalls": [
                    {"id": "tc-1", "name": "read_file", "status": "executing"}
                ],
                "tokens": {
                    "input": 2000,
                    "output": 450,
                    "cached": 1200,
                    "thoughts": 300,
                    "tool": 50,
                    "total": 2800
                }
            }
        ]
    });
    fs::write(&chat_file, initial.to_string()).unwrap();

    let mut tracker = TrackerState::default();
    let out1 = scan_gemini_dir(&gemini_dir, NOW, 3600, &mut tracker);
    assert_eq!(out1.sessions.len(), 1);
    let sess = &out1.sessions[0];
    assert_eq!(sess.agent, AgentKind::GeminiCli);
    assert_eq!(sess.session_id, "gemini:gem-sess-001");
    assert_eq!(sess.title_hint.as_deref(), Some("Implement Gemini CLI parser"));
    assert_eq!(sess.cwd.as_deref(), Some("E:/workspace/agent-hud"));
    assert_eq!(sess.model.as_deref(), Some("gemini-2.5-pro"));
    assert_eq!(sess.status, SessionStatus::Running);
    assert_eq!(sess.active_tools, vec!["read_file".to_string()]);
    assert_eq!(sess.last_duration_ms, Some(12_000));

    assert_eq!(out1.usages.len(), 1);
    let u1 = &out1.usages[0];
    assert_eq!(u1.event_key, "gemini_cli:gem-sess-001:g-1");
    // fresh_input = (2000 - 1200) + 50 tool = 850
    assert_eq!(u1.input_tokens, 850);
    assert_eq!(u1.output_tokens, 450);
    assert_eq!(u1.cache_read_tokens, 1200);
    assert_eq!(u1.reasoning_tokens, 300);
    // Tool names from the message's toolCalls ride on the emitted delta
    assert_eq!(u1.tools, vec!["read_file".to_string()]);

    // Grow file with a second turn; g-1 must NOT be emitted twice!
    let updated = json!({
        "sessionId": "gem-sess-001",
        "projectHash": "a1b2c3d4e5f6",
        "startTime": "2026-11-26T10:00:00.000Z",
        "lastUpdated": "2026-11-26T10:00:30.000Z",
        "summary": "Implement Gemini CLI parser",
        "messages": [
            {
                "id": "u-1",
                "timestamp": "2026-11-26T10:00:00.000Z",
                "type": "user",
                "content": "Parse real Gemini CLI session JSON files"
            },
            {
                "id": "g-1",
                "timestamp": "2026-11-26T10:00:12.000Z",
                "type": "gemini",
                "model": "gemini-2.5-pro",
                "content": "Reading files now.",
                "toolCalls": [{"id": "tc-1", "name": "read_file", "status": "success"}],
                "tokens": {"input": 2000, "output": 450, "cached": 1200, "thoughts": 300, "tool": 50}
            },
            {
                "id": "g-2",
                "timestamp": "2026-11-26T10:00:30.000Z",
                "type": "gemini",
                "model": "gemini-2.5-pro",
                "content": "All done!",
                "tokens": {"input": 1000, "output": 100, "cached": 500, "thoughts": 40}
            }
        ]
    });
    fs::write(&chat_file, updated.to_string()).unwrap();

    let out2 = scan_gemini_dir(&gemini_dir, NOW, 3600, &mut tracker);
    assert_eq!(out2.usages.len(), 1);
    assert_eq!(out2.usages[0].event_key, "gemini_cli:gem-sess-001:g-2");
    assert_eq!(out2.usages[0].input_tokens, 500);
    assert_eq!(out2.usages[0].reasoning_tokens, 40);
    // g-2 has no toolCalls, so its delta carries no tool names
    assert!(out2.usages[0].tools.is_empty());
}

#[test]
fn gemini_cli_detects_approval_wait_and_rate_limit_errors() {
    let mut tracker = TrackerState::default();
    let awaiting = json!({
        "sessionId": "gem-wait",
        "lastUpdated": NOW,
        "messages": [
            {"id": "u1", "type": "user", "content": [{"text": "Delete temp files"}]},
            {
                "id": "g1",
                "type": "gemini",
                "model": "gemini-2.5-flash",
                "toolCalls": [{"id": "t1", "name": "run_shell_command", "status": "awaiting_approval"}]
            }
        ]
    });
    let res = parse_chat_value(&awaiting, "gem-wait", None, NOW, NOW, &mut tracker).unwrap();
    assert_eq!(res.sessions[0].status, SessionStatus::WaitingApproval);
    assert_eq!(res.sessions[0].title_hint.as_deref(), Some("Delete temp files"));

    let limited = json!({
        "sessionId": "gem-429",
        "lastUpdated": NOW,
        "messages": [
            {"id": "e1", "type": "error", "content": "HTTP 429 RESOURCE_EXHAUSTED: quota exceeded"}
        ]
    });
    let res2 = parse_chat_value(&limited, "gem-429", None, NOW, NOW, &mut tracker).unwrap();
    assert_eq!(res2.sessions[0].status, SessionStatus::Error);
    assert!(res2.sessions[0].rate_limited);
}
