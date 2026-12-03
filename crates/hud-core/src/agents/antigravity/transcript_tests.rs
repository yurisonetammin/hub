use super::*;
use crate::agents::antigravity::reducer::scan_transcript_file;
use crate::agents::antigravity::scan;
use crate::agents::types::{ScanContext, TrackerState};
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::json;
use std::io::Write;
use std::path::PathBuf;
use tempfile::TempDir;

#[test]
fn cleans_user_request_tags_context_summary_and_metadata() {
    let raw = "<USER_REQUEST>\nFix the tests\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nnow\n</ADDITIONAL_METADATA>";
    assert_eq!(clean_user_content(raw), "Fix the tests");

    let without_wrapper = "Hello world\n<ADDITIONAL_METADATA>\nnow\n</ADDITIONAL_METADATA>\n<CONTEXT_SUMMARY>\nsummary\n</CONTEXT_SUMMARY>\n<USER_SETTINGS_CHANGE>\nopt\n</USER_SETTINGS_CHANGE>";
    assert_eq!(clean_user_content(without_wrapper), "Hello world");

    let nested = "<USER_REQUEST>\n<CONTEXT_SUMMARY>old</CONTEXT_SUMMARY>\nRefactor parser\n</USER_REQUEST>";
    assert_eq!(clean_user_content(nested), "Refactor parser");
}

#[test]
fn classifies_all_three_client_surfaces_from_paths() {
    let desktop = PathBuf::from(
        r"C:\Users\alice\.gemini\antigravity\brain\3e144c9b-bb25-4894-af49-508ecf3540c3\.system_generated\logs\transcript.jsonl",
    );
    let ide = PathBuf::from(
        "/Users/alice/.gemini/antigravity-ide/brain/aaaa-bbbb/.system_generated/logs/transcript.jsonl",
    );
    let cli = PathBuf::from(
        r"C:\Users\alice\.gemini\antigravity-cli\brain\cccc-dddd\.system_generated\logs\transcript.jsonl",
    );

    assert_eq!(client_from_path(&desktop).as_deref(), Some("Desktop"));
    assert_eq!(client_from_path(&ide).as_deref(), Some("IDE"));
    assert_eq!(client_from_path(&cli).as_deref(), Some("CLI"));
    assert_eq!(
        session_id_from_path(&desktop).as_deref(),
        Some("3e144c9b-bb25-4894-af49-508ecf3540c3")
    );
    assert_eq!(session_id_from_path(&ide).as_deref(), Some("aaaa-bbbb"));
    assert_eq!(session_id_from_path(&cli).as_deref(), Some("cccc-dddd"));
}

#[test]
fn reduces_full_transcript_lifecycle_5_tokens_and_deterministic_keys() {
    let dir = TempDir::new().unwrap();
    let transcript = dir
        .path()
        .join(".gemini")
        .join("antigravity")
        .join("brain")
        .join("3e144c9b-bb25-4894-af49-508ecf3540c3")
        .join(".system_generated")
        .join("logs")
        .join("transcript.jsonl");
    std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();

    let step0 = json!({
        "step_index": 0,
        "source": "USER_EXPLICIT",
        "type": "USER_INPUT",
        "status": "DONE",
        "created_at": "2026-10-26T05:58:56Z",
        "cwd": "E:/workspace/demo",
        "content": "<USER_REQUEST>\nInspect the workspace\n</USER_REQUEST>\n<ADDITIONAL_METADATA>meta</ADDITIONAL_METADATA>"
    });
    let step_sys = json!({
        "step_index": 1,
        "source": "SYSTEM",
        "type": "USER_INPUT",
        "created_at": "2026-10-26T05:58:57Z",
        "content": "Internal system prompt"
    });
    let step2 = json!({
        "step_index": 2,
        "source": "MODEL",
        "type": "PLANNER_RESPONSE",
        "status": "DONE",
        "model": "gemini-3-pro",
        "created_at": "2026-10-26T05:59:00Z",
        "input_tokens": 1000,
        "cache_read_tokens": 500,
        "cache_write_tokens": 200,
        "output_tokens": 160,
        "thinking_tokens": 40,
        "thinking": "Reading files first.",
        "tool_calls": [{"name": "read_file", "args": {"Path": "/tmp/a"}}]
    });
    std::fs::write(&transcript, format!("{step0}\n{step_sys}\n{step2}\n")).unwrap();

    let mut tracker = TrackerState::default();
    let out1 = scan_transcript_file(&transcript, &mut tracker, 1_761_458_340_000);
    assert_eq!(out1.sessions.len(), 1);
    let s1 = &out1.sessions[0];
    assert_eq!(s1.agent, AgentKind::Antigravity);
    assert_eq!(s1.session_id, "3e144c9b-bb25-4894-af49-508ecf3540c3");
    assert_eq!(s1.client_surface.as_deref(), Some("Desktop"));
    assert_eq!(s1.title_hint.as_deref(), Some("Inspect the workspace"));
    assert_eq!(s1.model.as_deref(), Some("gemini-3-pro"));
    assert_eq!(s1.status, SessionStatus::Running);
    assert_eq!(s1.active_tools, vec!["read_file"]);
    assert_eq!(s1.last_duration_ms, Some(4000));

    assert_eq!(out1.usages.len(), 1);
    let u1 = &out1.usages[0];
    assert_eq!(
        u1.event_key,
        "antigravity:3e144c9b-bb25-4894-af49-508ecf3540c3:step:2"
    );
    assert_eq!(u1.input_tokens, 1000);
    assert_eq!(u1.cache_read_tokens, 500);
    assert_eq!(u1.cache_write_tokens, 200);
    assert_eq!(u1.output_tokens, 120);
    assert_eq!(u1.reasoning_tokens, 40);
    assert_eq!(u1.duration_ms, Some(4000));

    // Re-scanning unchanged file emits zero duplicate usages.
    let dup = scan_transcript_file(&transcript, &mut tracker, 1_761_458_341_000);
    assert!(dup.sessions.is_empty());
    assert!(dup.usages.is_empty());

    // Append TOOL_RESPONSE then final DONE PLANNER_RESPONSE.
    let step3 = json!({
        "step_index": 3,
        "type": "TOOL_RESPONSE",
        "name": "read_file",
        "status": "DONE",
        "created_at": "2026-10-26T05:59:03Z"
    });
    let step4 = json!({
        "step_index": 4,
        "source": "MODEL",
        "type": "PLANNER_RESPONSE",
        "status": "DONE",
        "created_at": "2026-10-26T05:59:10Z",
        "input_tokens": 1200,
        "cache_read_tokens": 1000,
        "output_tokens": 80,
        "content": "Intro.\n\nAll done."
    });
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&transcript)
        .unwrap();
    writeln!(f, "{step3}\n{step4}").unwrap();

    let out2 = scan_transcript_file(&transcript, &mut tracker, 1_761_458_350_000);
    assert_eq!(out2.sessions.len(), 1);
    let s2 = &out2.sessions[0];
    assert_eq!(s2.status, SessionStatus::Done);
    assert!(s2.active_tools.is_empty());
    assert_eq!(s2.activity, "All done.");
    assert_eq!(s2.last_duration_ms, Some(7000));
    assert_eq!(out2.usages.len(), 1);
    assert_eq!(
        out2.usages[0].event_key,
        "antigravity:3e144c9b-bb25-4894-af49-508ecf3540c3:step:4"
    );
}

#[test]
fn maps_canceled_error_and_rate_limit_statuses_cleanly() {
    let dir = TempDir::new().unwrap();
    let transcript = dir
        .path()
        .join(".gemini")
        .join("antigravity-ide")
        .join("brain")
        .join("sess-cancel")
        .join(".system_generated")
        .join("logs")
        .join("transcript.jsonl");
    std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();

    let canceled = json!({
        "step_index": 1,
        "type": "PLANNER_RESPONSE",
        "status": "CANCELED",
        "created_at": "2026-10-26T06:00:00Z"
    });
    std::fs::write(&transcript, format!("{canceled}\n")).unwrap();

    let mut tracker = TrackerState::default();
    let out1 = scan_transcript_file(&transcript, &mut tracker, 1_761_458_400_000);
    assert_eq!(out1.sessions[0].client_surface.as_deref(), Some("IDE"));
    assert_eq!(out1.sessions[0].status, SessionStatus::Idle);

    let err = json!({
        "step_index": 2,
        "type": "PLANNER_RESPONSE",
        "status": "ERROR",
        "error": "HTTP 429 RESOURCE_EXHAUSTED: rate limit exceeded",
        "created_at": "2026-10-26T06:00:05Z"
    });
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&transcript)
        .unwrap();
    writeln!(f, "{err}").unwrap();

    let out2 = scan_transcript_file(&transcript, &mut tracker, 1_761_458_405_000);
    assert_eq!(out2.sessions[0].status, SessionStatus::Error);
    assert!(out2.sessions[0].rate_limited);
}

#[test]
fn scan_discovers_all_three_surfaces_simultaneously() {
    let dir = TempDir::new().unwrap();
    for (surface, id) in [
        ("antigravity", "conv-desktop"),
        ("antigravity-ide", "conv-ide"),
        ("antigravity-cli", "conv-cli"),
    ] {
        let p = dir
            .path()
            .join(".gemini")
            .join(surface)
            .join("brain")
            .join(id)
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let line = json!({
            "step_index": 0,
            "source": "USER_EXPLICIT",
            "type": "USER_INPUT",
            "created_at": "2026-10-26T06:00:00Z",
            "content": format!("<USER_REQUEST>Hello from {surface}</USER_REQUEST>")
        });
        std::fs::write(&p, format!("{line}\n")).unwrap();
    }

    let ctx = ScanContext {
        homes: vec![dir.path().to_path_buf()],
        primary_home: Some(dir.path().to_path_buf()),
        appdata: None,
        local_appdata: None,
        now_ms: 1_761_458_400_000,
        web_sessions: Default::default(),
    };
    let mut tracker = TrackerState::default();
    let out = scan(&ctx, &mut tracker);
    let surfaces: Vec<_> = out
        .sessions
        .iter()
        .filter_map(|s| s.client_surface.as_deref())
        .collect();
    assert!(surfaces.contains(&"Desktop"));
    assert!(surfaces.contains(&"IDE"));
    assert!(surfaces.contains(&"CLI"));
}
