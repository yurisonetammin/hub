use super::account::{build_account_quota, parse_rate_limits_windows, read_cached_usage, resolve_plan};
use super::registry_file::{entrypoint_to_surface, scan_registry, LiveProcessStatus};
use super::routes::{classify_base_url, detect_route, RouteKind};
use super::scan_config_dir;
use crate::agents::types::{QuotaStatus, TrackerState, UsageMark};
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::json;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

#[test]
fn routes_classify_official_local_free_and_third_party_relays() {
    let official = classify_base_url(None, None);
    assert_eq!(official.kind, RouteKind::OfficialAnthropic);
    assert!(!official.is_local_free);
    assert_eq!(official.provider, "anthropic");

    let anthropic_url = classify_base_url(Some("https://api.anthropic.com"), None);
    assert_eq!(anthropic_url.kind, RouteKind::OfficialAnthropic);
    assert!(!anthropic_url.is_local_free);

    for local_url in [
        "http://localhost:11434/v1",
        "http://127.0.0.1:1234/v1",
        "http://192.168.1.20:8000/v1",
        "ollama",
    ] {
        let info = classify_base_url(Some(local_url), None);
        assert_eq!(info.kind, RouteKind::LocalFree, "{local_url}");
        assert!(info.is_local_free, "{local_url}");
    }

    let glm = classify_base_url(Some("https://api.z.ai/api/anthropic"), Some("sk-glm".into()));
    assert_eq!(glm.kind, RouteKind::ThirdPartyRelay);
    assert!(!glm.is_local_free);
    assert_eq!(glm.provider, "glm");

    let kimi = classify_base_url(Some("https://api.kimi.com/coding"), None);
    assert_eq!(kimi.provider, "kimi");
    assert_eq!(kimi.kind, RouteKind::ThirdPartyRelay);
}

#[test]
fn settings_local_overrides_settings_json_for_route() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("settings.json"),
        r#"{"env":{"ANTHROPIC_BASE_URL":"https://api.z.ai/api/anthropic"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("settings.local.json"),
        r#"{"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:11434/v1"}}"#,
    )
    .unwrap();
    let route = detect_route(dir.path());
    assert_eq!(route.kind, RouteKind::LocalFree);
    assert!(route.is_local_free);
    assert_eq!(route.provider, "ollama");
}

#[test]
fn registry_reads_sessions_pid_json_and_picks_highest_priority_status() {
    let dir = TempDir::new().unwrap();
    let sess_dir = dir.path().join("sessions");
    fs::create_dir_all(&sess_dir).unwrap();
    let sid = "11111111-2222-3333-4444-555555555555";
    fs::write(
        sess_dir.join("4201.json"),
        json!({
            "pid": 4201,
            "sessionId": sid,
            "cwd": "E:/work/demo",
            "entrypoint": "claude-desktop",
            "status": "busy",
            "pidDomain": "win32",
            "version": "2.1.318"
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        sess_dir.join("4202.json"),
        json!({
            "pid": 4202,
            "sessionId": sid,
            "status": "waiting"
        })
        .to_string(),
    )
    .unwrap();

    let map = scan_registry(dir.path());
    let entry = map.get(sid).expect("session found");
    assert_eq!(entry.status, Some(LiveProcessStatus::Waiting));
    assert_eq!(entry.cwd.as_deref(), Some("E:/work/demo"));
    assert_eq!(entry.client_surface().as_deref(), Some("Desktop"));
    assert_eq!(entrypoint_to_surface(Some("claude-vscode"), None).as_deref(), Some("IDE"));
    assert_eq!(entrypoint_to_surface(Some("cli"), None).as_deref(), Some("CLI"));
}

#[test]
fn transcript_parses_five_tokens_subagents_compaction_tools_and_dedupes_blocks() {
    let dir = TempDir::new().unwrap();
    let proj = dir.path().join("projects").join("demo-proj");
    let sub_dir = proj.join("11111111-2222-3333-4444-555555555555").join("subagents");
    fs::create_dir_all(&sub_dir).unwrap();
    fs::write(
        dir.path().join("settings.json"),
        r#"{"env":{"ANTHROPIC_BASE_URL":"http://localhost:11434/v1"}}"#,
    )
    .unwrap();

    let sid = "11111111-2222-3333-4444-555555555555";
    let main_log = proj.join(format!("{sid}.jsonl"));
    let lines = [
        // api-request-blob must be ignored
        json!({"type":"api-request-blob","message":{"role":"user","content":"noise"}}).to_string(),
        json!({
            "type": "user",
            "sessionId": sid,
            "cwd": "E:/repo/hud",
            "entrypoint": "cli",
            "timestamp": "2026-11-26T10:00:00.000Z",
            "message": {"role": "user", "content": "Refactor the auth layer"}
        })
        .to_string(),
        json!({"type":"ai-title","aiTitle":"Auth Refactor"}).to_string(),
        json!({"type":"system","subtype":"compact_boundary","timestamp":"2026-11-26T10:00:02.000Z"}).to_string(),
        // First streaming block for msg_1
        json!({
            "type": "assistant",
            "sessionId": sid,
            "timestamp": "2026-11-26T10:00:03.000Z",
            "message": {
                "id": "msg_1",
                "model": "claude-opus-4-5",
                "content": [{"type": "tool_use", "id": "tu_1", "name": "Read"}],
                "usage": {
                    "input_tokens": 1000,
                    "output_tokens": 200,
                    "cache_read_input_tokens": 500,
                    "cache_creation_input_tokens": 100,
                    "output_tokens_details": {"thinking_tokens": 80}
                }
            }
        })
        .to_string(),
        // Final block for same msg_1 with updated output_tokens (only delta should be emitted)
        json!({
            "type": "assistant",
            "sessionId": sid,
            "timestamp": "2026-11-26T10:00:05.000Z",
            "message": {
                "id": "msg_1",
                "model": "claude-opus-4-5",
                "stop_reason": "end_turn",
                "content": [{"type": "text", "text": "Done"}],
                "usage": {
                    "input_tokens": 1000,
                    "output_tokens": 300,
                    "cache_read_input_tokens": 500,
                    "cache_creation_input_tokens": 100,
                    "output_tokens_details": {"thinking_tokens": 100}
                }
            }
        })
        .to_string(),
        // tool_result rows also appear as type "user" but must not emit prompt marks
        json!({
            "type": "user",
            "sessionId": sid,
            "timestamp": "2026-11-26T10:00:06.000Z",
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "tu_prev", "content": "ok"}]}
        })
        .to_string(),
    ];
    fs::write(&main_log, lines.join("\n") + "\n").unwrap();

    // Subagent transcript
    let sub_log = sub_dir.join("agent-sub1.jsonl");
    fs::write(
        &sub_log,
        json!({
            "type": "assistant",
            "sessionId": sid,
            "timestamp": "2026-11-26T10:00:04.000Z",
            "requestId": "req_sub_9",
            "message": {
                "model": "claude-sonnet-4",
                "stop_reason": "end_turn",
                "content": [{"type": "text", "text": "Subagent finished"}],
                "usage": {"input_tokens": 400, "output_tokens": 50}
            }
        })
        .to_string()
            + "\n",
    )
    .unwrap();

    let mut tracker = TrackerState::default();
    let out = scan_config_dir(dir.path(), &mut tracker, 3600);

    assert_eq!(out.sessions.len(), 2);
    let main = out.sessions.iter().find(|s| s.session_id == sid).unwrap();
    assert_eq!(main.title_hint.as_deref(), Some("Auth Refactor"));
    assert_eq!(main.model.as_deref(), Some("claude-opus-4-5"));
    assert_eq!(main.client_surface.as_deref(), Some("CLI"));
    assert!(main.compacted);
    assert_eq!(main.status, SessionStatus::Done);
    assert_eq!(main.last_duration_ms, Some(5000));

    let sub = out.sessions.iter().find(|s| s.session_id != sid).unwrap();
    assert_eq!(sub.parent_session_id.as_deref(), Some(sid));

    // Verify msg_1 emitted additive non-double-counted tokens totaling (1000 in, 200 out, 100 reasoning, 500 read, 100 write)
    let msg1_usages: Vec<_> = out
        .usages
        .iter()
        .filter(|u| u.event_key == format!("claude_code:{sid}:m:msg_1"))
        .collect();
    assert_eq!(msg1_usages.len(), 2);
    assert_eq!(msg1_usages.iter().map(|u| u.input_tokens).sum::<u64>(), 1000);
    assert_eq!(msg1_usages.iter().map(|u| u.output_tokens).sum::<u64>(), 200);
    assert_eq!(msg1_usages.iter().map(|u| u.reasoning_tokens).sum::<u64>(), 100);
    assert_eq!(msg1_usages.iter().map(|u| u.cache_read_tokens).sum::<u64>(), 500);
    assert_eq!(msg1_usages.iter().map(|u| u.cache_write_tokens).sum::<u64>(), 100);
    assert!(msg1_usages.iter().all(|u| u.is_local_free && u.model_provider.as_deref() == Some("ollama")));

    // Tool names observed on the API call: first block called Read, final block is text-only
    assert_eq!(msg1_usages[0].tools, vec!["Read".to_string()]);
    assert!(msg1_usages[1].tools.is_empty());

    // Turn marks: one prompt (real user text) + one compaction, main session only.
    // tool_result rows and the subagent transcript must not emit marks.
    assert_eq!(out.marks.len(), 2);
    let prompt = out.marks.iter().find(|m| m.kind == UsageMark::PROMPT).unwrap();
    assert_eq!(prompt.agent, AgentKind::ClaudeCode);
    assert_eq!(prompt.session_id, sid);
    assert_eq!(prompt.at_ms, 1_795_687_200_000); // 2026-11-26T10:00:00Z
    let compaction = out.marks.iter().find(|m| m.kind == UsageMark::COMPACTION).unwrap();
    assert_eq!(compaction.session_id, sid);
    assert_eq!(compaction.at_ms, 1_795_687_202_000); // 2026-11-26T10:00:02Z

    // Subagent used requestId fallback key
    assert!(out
        .usages
        .iter()
        .any(|u| u.event_key.ends_with(":r:req_sub_9")));
}

#[test]
fn claude_account_parses_cached_utilization_windows_and_plan_tiers() {
    let now = 1_800_000_000_000i64;
    let config = json!({
        "oauthAccount": {
            "accountUuid": "acct-123",
            "emailAddress": "dev@example.com",
            "organizationType": "claude_max",
            "userRateLimitTier": "default_claude_max_20x"
        },
        "cachedUsageUtilization": {
            "accountUuid": "acct-123",
            "fetchedAtMs": now - 15_000,
            "utilization": {
                "five_hour": {"utilization": 42.5, "resets_at": "2026-11-26T15:00:00Z"},
                "seven_day": {"utilization": 65.0, "resets_at": "2026-12-01T00:00:00Z"},
                "seven_day_opus": {"utilization": 18.0, "resets_at": "2026-12-01T00:00:00Z"},
                "limits": [
                    {
                        "kind": "weekly_scoped",
                        "percent": 25.0,
                        "scope": {"model": {"display_name": "Claude Sonnet 4.5"}}
                    }
                ]
            }
        }
    });

    assert_eq!(resolve_plan(&config["oauthAccount"]).as_deref(), Some("max_20x"));
    let rec = read_cached_usage(&config, now).unwrap();
    assert!(rec.is_fresh(now));

    let windows = parse_rate_limits_windows(rec.utilization).unwrap();
    assert_eq!(windows.len(), 4);
    assert_eq!(windows[0].label, "5h Session");
    assert_eq!(windows[0].used_pct, Some(42.5));
    assert_eq!(windows[0].remaining_pct, Some(57.5));
    assert_eq!(windows[1].label, "7d All Models");
    assert_eq!(windows[2].label, "7d Opus");
    assert_eq!(windows[3].label, "7d Sonnet");

    let view = build_account_quota(Path::new("/home/u/.claude"), &config, None, now, None).unwrap();
    assert_eq!(view.agent, AgentKind::ClaudeCode);
    assert_eq!(view.status, QuotaStatus::Ok);
    assert_eq!(view.plan.as_deref(), Some("max_20x"));
    assert_eq!(view.account_label.as_deref(), Some("dev@example.com"));
    assert_eq!(view.windows.len(), 4);
}
