use super::account::{
    complete_identity, decode_jwt_claims, interpret_app_server_result, read_auth_identity,
};
use super::filter::{extract_user_prompt, is_real_user_text, is_user_words, CONTEXT_OPENINGS};
use super::providers::{classify_provider, parse_config_providers, parse_default_provider};
use super::scanner::{scan_codex_home, scan_rollout_file};
use super::session_limits::{parse_rate_limits_to_view, read_home_session_limits};
use super::transcript::rollout_segment;
use crate::agents::types::{QuotaStatus, ScanOutput, TrackerState, UsageMark};
use crate::protocol::{AgentKind, SessionStatus};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::json;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

const NOW_MS: i64 = 1_793_000_000_000;

#[test]
fn filters_all_seven_system_context_classes_and_keeps_real_prompts() {
    for opening in CONTEXT_OPENINGS {
        let injected = format!("{opening}\ninternal context");
        assert!(!is_real_user_text(&injected), "should filter {opening}");
        let msg = json!({
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "user",
                "content": [{ "type": "input_text", "text": injected }]
            }
        });
        assert!(!is_user_words(&msg));
        assert!(extract_user_prompt(&msg).is_none());
    }

    let real_msg = json!({
        "type": "response_item",
        "payload": {
            "type": "message",
            "role": "user",
            "internal_chat_message_metadata_passthrough": {
                "content_item_kinds": ["user.text"]
            },
            "content": [{ "type": "input_text", "text": "  Fix   the rollout parser  " }]
        }
    });
    assert!(is_user_words(&real_msg));
    assert_eq!(
        extract_user_prompt(&real_msg).as_deref(),
        Some("Fix the rollout parser")
    );
}

#[test]
fn scans_rollout_5_tokens_timing_context_window_compaction_and_zstd_parity() {
    let dir = TempDir::new().unwrap();
    let day = dir.path().join("sessions").join("2026").join("10").join("26");
    fs::create_dir_all(&day).unwrap();

    let lines = [
        json!({
            "timestamp": "2026-10-26T05:00:00Z",
            "type": "session_meta",
            "payload": {
                "id": "thread-main-1",
                "cwd": "E:/repo/hud",
                "model_provider": "openai",
                "originator": "Codex Desktop"
            }
        }),
        json!({
            "timestamp": "2026-10-26T05:00:01Z",
            "type": "turn_context",
            "payload": { "model": "gpt-5.3-codex" }
        }),
        json!({
            "timestamp": "2026-10-26T05:00:01Z",
            "type": "event_msg",
            "payload": { "type": "task_started" }
        }),
        json!({
            "timestamp": "2026-10-26T05:00:02Z",
            "type": "event_msg",
            "payload": { "type": "user_message", "message": "Upgrade Codex telemetry" }
        }),
        // Tool call observed between the request and the next token_count event
        json!({
            "timestamp": "2026-10-26T05:00:04Z",
            "type": "response_item",
            "payload": { "type": "function_call", "call_id": "call_1", "name": "shell" }
        }),
        json!({
            "timestamp": "2026-10-26T05:00:05Z",
            "type": "token_usage_record",
            "payload": {}
        }),
        json!({
            "timestamp": "2026-10-26T05:00:05Z",
            "type": "event_msg",
            "payload": {
                "type": "token_count",
                "info": {
                    "model_context_window": 272000,
                    "total_token_usage": {
                        "input_tokens": 1500,
                        "cached_input_tokens": 400,
                        "cache_write_input_tokens": 100,
                        "output_tokens": 250,
                        "reasoning_output_tokens": 90
                    }
                }
            }
        }),
        json!({
            "timestamp": "2026-10-26T05:00:08Z",
            "type": "compacted",
            "payload": {}
        }),
        json!({
            "timestamp": "2026-10-26T05:00:10Z",
            "type": "event_msg",
            "payload": {
                "type": "task_complete",
                "error": { "codex_error_info": "usage_limit_exceeded" }
            }
        }),
    ];
    let body = lines
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";

    let plain = day.join("rollout-2026-10-26T05-00-00-thread-main-1_1.jsonl");
    fs::write(&plain, &body).unwrap();
    assert_eq!(
        rollout_segment(&plain),
        "rollout-2026-10-26T05-00-00-thread-main-1_1.jsonl"
    );

    let mut tracker = TrackerState::default();
    let mut out = ScanOutput::default();
    scan_codex_home(dir.path(), NOW_MS, &mut tracker, &mut out);

    assert_eq!(out.sessions.len(), 1);
    let sess = &out.sessions[0];
    assert_eq!(sess.agent, AgentKind::Codex);
    assert_eq!(sess.session_id, "thread-main-1");
    assert_eq!(sess.client_surface.as_deref(), Some("Desktop"));
    assert_eq!(sess.title_hint.as_deref(), Some("Upgrade Codex telemetry"));
    assert_eq!(sess.model.as_deref(), Some("gpt-5.3-codex"));
    assert_eq!(sess.context_window, Some(272000));
    assert_eq!(sess.last_duration_ms, Some(3000));
    assert!(sess.compacted);
    assert!(sess.rate_limited);
    assert_eq!(sess.status, SessionStatus::Error);

    assert_eq!(out.usages.len(), 1);
    let u = &out.usages[0];
    assert_eq!(u.input_tokens, 1000); // 1500 - 400 - 100
    assert_eq!(u.cache_read_tokens, 400);
    assert_eq!(u.cache_write_tokens, 100);
    assert_eq!(u.output_tokens, 160); // 250 - 90
    assert_eq!(u.reasoning_tokens, 90);
    assert_eq!(u.duration_ms, Some(3000));
    assert_eq!(u.context_window, Some(272000));
    assert!(!u.is_local_free);
    // Tool name from the response_item function_call rides on the next token_count delta
    assert_eq!(u.tools, vec!["shell".to_string()]);
    let plain_key = u.event_key.clone();

    // Turn marks: task_started (prompt) + compacted (compaction), main thread only
    assert_eq!(out.marks.len(), 2);
    assert_eq!(out.marks[0].agent, AgentKind::Codex);
    assert_eq!(out.marks[0].session_id, "thread-main-1");
    assert_eq!(out.marks[0].kind, UsageMark::PROMPT);
    assert_eq!(out.marks[0].at_ms, 1_792_990_801_000); // 2026-10-26T05:00:01Z
    assert_eq!(out.marks[1].kind, UsageMark::COMPACTION);
    assert_eq!(out.marks[1].at_ms, 1_792_990_808_000); // 2026-10-26T05:00:08Z

    // Re-scanning unchanged plain file emits zero duplicate records.
    let mut dup = ScanOutput::default();
    scan_codex_home(dir.path(), NOW_MS, &mut tracker, &mut dup);
    assert!(dup.usages.is_empty());
    assert!(dup.marks.is_empty());

    // Compressing the exact same rollout into `.jsonl.zst` produces the IDENTICAL `event_key`!
    let zst_path = day.join("rollout-2026-10-26T05-00-00-thread-main-1_1.jsonl.zst");
    let compressed = zstd::stream::encode_all(body.as_bytes(), 1).unwrap();
    fs::write(&zst_path, compressed).unwrap();
    let mut zst_tracker = TrackerState::default();
    let mut zst_out = ScanOutput::default();
    scan_rollout_file(&zst_path, None, &[], NOW_MS, &mut zst_tracker, &mut zst_out);
    assert_eq!(zst_out.usages.len(), 1);
    assert_eq!(zst_out.usages[0].event_key, plain_key);
}

#[test]
fn links_thread_spawn_subagents_skips_inherited_and_suppresses_guardian() {
    let dir = TempDir::new().unwrap();
    let day = dir.path().join("sessions").join("2026").join("10").join("26");
    fs::create_dir_all(&day).unwrap();

    let parent_path = day.join("rollout-2026-10-26T05-00-00-parent.jsonl");
    fs::write(
        &parent_path,
        format!(
            "{}\n{}\n",
            json!({
                "timestamp": "2026-10-26T05:00:00Z",
                "type": "session_meta",
                "payload": { "id": "parent-1", "cwd": "E:/repo" }
            }),
            json!({
                "timestamp": "2026-10-26T05:00:01Z",
                "type": "event_msg",
                "payload": { "type": "task_started" }
            })
        ),
    )
    .unwrap();

    let child_path = day.join("rollout-2026-10-26T05-00-02-child.jsonl");
    fs::write(
        &child_path,
        format!(
            "{}\n{}\n{}\n",
            json!({
                "timestamp": "2026-10-26T05:00:02Z",
                "type": "session_meta",
                "payload": {
                    "id": "child-1",
                    "subagent_history_start_ordinal": 5,
                    "source": {
                        "subagent": {
                            "thread_spawn": {
                                "parent_thread_id": "parent-1",
                                "agent_path": "agents/reviewer"
                            }
                        }
                    }
                }
            }),
            // Inherited ordinal <= 5 MUST NOT be billed again
            json!({
                "timestamp": "2026-10-26T05:00:03Z",
                "ordinal": 3,
                "type": "event_msg",
                "payload": {
                    "type": "token_count",
                    "info": { "total_token_usage": { "input_tokens": 500, "output_tokens": 50 } }
                }
            }),
            // Own ordinal > 5 IS billed (delta over cumulative counter)
            json!({
                "timestamp": "2026-10-26T05:00:04Z",
                "ordinal": 6,
                "type": "event_msg",
                "payload": {
                    "type": "token_count",
                    "info": { "total_token_usage": { "input_tokens": 700, "output_tokens": 80 } }
                }
            })
        ),
    )
    .unwrap();

    let guardian_path = day.join("rollout-2026-10-26T05-00-05-guardian.jsonl");
    fs::write(
        &guardian_path,
        format!(
            "{}\n",
            json!({
                "timestamp": "2026-10-26T05:00:05Z",
                "type": "session_meta",
                "payload": {
                    "id": "guardian-1",
                    "source": { "subagent": { "other": "guardian" } }
                }
            })
        ),
    )
    .unwrap();

    let mut tracker = TrackerState::default();
    let mut out = ScanOutput::default();
    scan_codex_home(dir.path(), NOW_MS, &mut tracker, &mut out);

    // Guardian internal session is suppressed; parent + child remain.
    assert_eq!(out.sessions.len(), 2);
    let parent = out.sessions.iter().find(|s| s.session_id == "parent-1").unwrap();
    let child = out.sessions.iter().find(|s| s.session_id == "child-1").unwrap();
    assert_eq!(parent.subagent_count, Some(1));
    assert_eq!(child.parent_session_id.as_deref(), Some("parent-1"));
    assert_eq!(child.title_hint.as_deref(), Some("reviewer"));

    // Only own delta (200 in, 30 out) is metered for child-1; inherited 500/50 skipped!
    assert_eq!(out.usages.len(), 1);
    assert_eq!(out.usages[0].input_tokens, 200);
    assert_eq!(out.usages[0].output_tokens, 30);

    // Turn marks only come from the main parent thread: the thread-spawn child and
    // guardian rollouts must not emit any (the child has no task_started anyway).
    assert_eq!(out.marks.len(), 1);
    assert_eq!(out.marks[0].session_id, "parent-1");
    assert_eq!(out.marks[0].kind, UsageMark::PROMPT);
}

#[test]
fn classifies_local_free_and_custom_providers_from_config_toml() {
    let toml = r#"
model_provider = "local_vllm"

[model_providers.local_vllm]
base_url = "http://127.0.0.1:8000/v1"

[model_providers.relay]
base_url = "https://relay.example.com/v1"
env_key = "RELAY_API_KEY"
"#;
    let default_p = parse_default_provider(toml);
    let configured = parse_config_providers(toml);
    assert_eq!(default_p.as_deref(), Some("local_vllm"));
    assert_eq!(configured.len(), 2);

    assert_eq!(
        classify_provider(None, default_p.as_deref(), &configured),
        (Some("local_vllm".into()), true)
    );
    assert_eq!(
        classify_provider(Some("ollama"), None, &configured),
        (Some("ollama".into()), true)
    );
    assert_eq!(
        classify_provider(Some("relay"), None, &configured),
        (Some("relay".into()), false)
    );
    assert_eq!(
        classify_provider(Some("openai"), None, &configured),
        (Some("openai".into()), false)
    );
}

#[test]
fn parses_5h_and_weekly_rate_limits_auth_jwt_and_session_fallback() {
    let dir = TempDir::new().unwrap();
    let payload_b64 = URL_SAFE_NO_PAD.encode(r#"{"email":"Alice@Example.com"}"#);
    let fake_jwt = format!("eyJhbGciOiJub25lIn0.{payload_b64}.sig");
    fs::write(
        dir.path().join("auth.json"),
        json!({
            "tokens": {
                "account_id": "ws-123",
                "id_token": fake_jwt
            }
        })
        .to_string(),
    )
    .unwrap();

    assert_eq!(
        decode_jwt_claims(&fake_jwt).unwrap()["email"],
        "Alice@Example.com"
    );
    assert_eq!(
        read_auth_identity(dir.path()),
        (Some("ws-123".into()), Some("Alice@Example.com".into()))
    );
    assert_eq!(
        complete_identity(dir.path(), Some("ws-123"), None),
        (Some("ws-123".into()), Some("Alice@Example.com".into()))
    );

    // Live app-server 5h + Weekly limits
    let limits = json!({
        "accountId": "ws-123",
        "rateLimits": {
            "limitId": "codex",
            "planType": "plus",
            "primary": { "usedPercent": 35.0, "windowDurationMins": 300, "resetsAt": 1793010000 },
            "secondary": { "usedPercent": 12.5, "windowDurationMins": 10080, "resetsAt": 1793600000 }
        }
    });
    let view = parse_rate_limits_to_view(
        &limits,
        &json!({ "email": "alice@example.com" }),
        None,
        None,
        dir.path(),
        NOW_MS,
    )
    .unwrap();
    assert_eq!(view.status, QuotaStatus::Ok);
    assert_eq!(view.plan.as_deref(), Some("plus"));
    assert_eq!(view.windows.len(), 2);
    assert_eq!(view.windows[0].label, "5h");
    assert_eq!(view.windows[0].used_pct, Some(35.0));
    assert_eq!(view.windows[1].label, "Weekly");
    assert_eq!(view.windows[1].remaining_pct, Some(87.5));

    // AuthRequired when app-server refuses unsigned CLI
    let unauth = interpret_app_server_result(
        Path::new("/tmp/codex"),
        None,
        &json!(null),
        Some("unauthorized"),
        Some(true),
        NOW_MS,
    )
    .unwrap();
    assert_eq!(unauth.status, QuotaStatus::AuthRequired);

    // Session-log rate-limits fallback from rollout tail
    let day = dir.path().join("sessions").join("2026").join("10").join("26");
    fs::create_dir_all(&day).unwrap();
    let log = day.join("rollout-2026-10-26T06-00-00-desk.jsonl");
    fs::write(
        &log,
        format!(
            "{}\n{}\n",
            json!({
                "timestamp": "2026-10-26T06:00:00Z",
                "type": "session_meta",
                "payload": {
                    "id": "desk-1",
                    "creator_account_id": "ws-desk-9",
                    "originator": "Codex Desktop"
                }
            }),
            json!({
                "timestamp": "2026-10-26T06:01:00Z",
                "type": "event_msg",
                "payload": {
                    "type": "token_count",
                    "rate_limits": {
                        "plan_type": "pro",
                        "primary": { "used_percent": 100.0, "window_minutes": 300, "resets_at": 1793020000 },
                        "secondary": { "used_percent": 40.0, "window_minutes": 10080 }
                    }
                }
            })
        ),
    )
    .unwrap();
    let fallback = read_home_session_limits(dir.path(), NOW_MS);
    assert_eq!(fallback.len(), 1);
    assert_eq!(fallback[0].id, "codex:ws:ws-desk-9");
    assert_eq!(fallback[0].status, QuotaStatus::RateLimited);
    assert_eq!(fallback[0].windows.len(), 2);
}

#[test]
fn parses_codex_reset_credits_sorted_by_earliest_expiry() {
    let limits = json!({
        "accountId": "ws-rc",
        "rateLimits": {
            "limitId": "codex",
            "planType": "pro",
            "primary": { "usedPercent": 42.0, "windowDurationMins": 300, "resetsAt": 1793010000 }
        },
        "rateLimitResetCredits": {
            "availableCount": 2,
            "credits": [
                { "id": "rc-late", "expiresAt": "2026-12-20T00:00:00Z" },
                { "id": "rc-early", "expiresAt": 1796500000 }
            ]
        }
    });
    let view = parse_rate_limits_to_view(
        &limits,
        &json!({ "email": "pro@example.com" }),
        None,
        None,
        Path::new("/tmp/codex"),
        NOW_MS,
    )
    .unwrap();
    let rc = view.reset_credits.expect("reset credits parsed");
    assert_eq!(rc.available_count, 2);
    assert_eq!(rc.credits.len(), 2);
    assert_eq!(rc.credits[0].id, "rc-early");
    assert_eq!(rc.credits[0].expires_at_ms, Some(1_796_500_000_000));
    assert_eq!(rc.earliest_expires_at_ms, Some(1_796_500_000_000));
    assert_eq!(rc.credits[1].id, "rc-late");
}
