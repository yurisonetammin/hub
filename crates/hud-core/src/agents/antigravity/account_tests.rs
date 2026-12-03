use super::*;
use crate::agents::antigravity::cli::parse_cli_usage;
use crate::agents::antigravity::quotas::parse_service_account;
use crate::agents::antigravity::service::{parse_cli_flag, parse_daemon_json, ServiceReading};
use crate::agents::antigravity::statusline::{parse_report, sanitize};
use crate::agents::types::{QuotaStatus, ScanContext};
use crate::protocol::AgentKind;
use serde_json::json;
use std::cell::Cell;
use tempfile::TempDir;

const NOW_MS: i64 = 1_792_742_400_000; // 2026-10-23T08:00:00Z

fn status_body(email: &str) -> Value {
    json!({
        "userStatus": {
            "email": email,
            "userTier": { "name": "Google AI Pro" },
            "cascadeModelConfigData": {
                "clientModelConfigs": [
                    {
                        "label": "Gemini 3 Pro",
                        "modelOrAlias": { "model": "gemini-3-pro" },
                        "quotaInfo": { "remainingFraction": 0.25, "resetTime": "2026-10-23T12:00:00Z" }
                    },
                    {
                        "label": "Gemini 3 Flash",
                        "modelOrAlias": { "model": "gemini-3-flash" },
                        "quotaInfo": { "remainingFraction": 0.5 }
                    },
                    {
                        "label": "Claude Sonnet",
                        "modelOrAlias": { "model": "claude-sonnet" },
                        "quotaInfo": { "remainingFraction": 1.0 }
                    },
                    {
                        "label": "Gemini Lite",
                        "modelOrAlias": { "model": "gemini-lite" },
                        "quotaInfo": { "remainingFraction": 0.0 }
                    }
                ]
            }
        }
    })
}

fn summary_body() -> Value {
    json!({
        "response": {
            "groups": [
                {
                    "displayName": "Gemini Models",
                    "buckets": [
                        {
                            "bucketId": "gemini-weekly",
                            "displayName": "Weekly Limit Remaining",
                            "window": "weekly",
                            "remainingFraction": 0.75,
                            "resetTime": "2026-11-02T00:00:00Z"
                        },
                        {
                            "bucketId": "gemini-5h",
                            "displayName": "Five Hour Limit Remaining",
                            "window": "5h",
                            "remainingFraction": 1.0,
                            "resetTime": "2026-10-23T13:00:00Z"
                        }
                    ]
                },
                {
                    "displayName": "Claude and GPT models",
                    "buckets": [
                        {
                            "bucketId": "3p-weekly",
                            "displayName": "Weekly Limit Remaining",
                            "window": "weekly",
                            "remainingFraction": 0.2,
                            "resetTime": "2026-10-26T15:00:00Z"
                        },
                        {
                            "bucketId": "3p-5h",
                            "displayName": "Five Hour Limit Remaining",
                            "window": "5h",
                            "remainingFraction": 0.5,
                            "resetTime": "2026-10-23T13:00:00Z"
                        }
                    ]
                }
            ]
        }
    })
}

fn cli_usage_body() -> Value {
    json!({
        "status": "SUCCESS",
        "num_turns": 0,
        "command": {
            "name": "usage",
            "data": {
                "groups": [
                    {
                        "name": "Gemini Models",
                        "buckets": [
                            {
                                "id": "gemini-weekly",
                                "name": "Weekly Limit Remaining",
                                "window": "weekly",
                                "remaining_fraction": 0.75,
                                "reset_time": "2026-10-30T00:00:00Z"
                            },
                            {
                                "id": "gemini-5h",
                                "name": "Five Hour Limit Remaining",
                                "window": "5h",
                                "remaining_fraction": 1.0
                            }
                        ]
                    },
                    {
                        "name": "Claude and GPT models",
                        "buckets": [
                            {
                                "id": "3p-weekly",
                                "name": "Weekly Limit Remaining",
                                "window": "weekly",
                                "remaining_fraction": 0.5
                            },
                            {
                                "id": "3p-5h",
                                "name": "Five Hour Limit Remaining",
                                "window": "5h",
                                "remaining_fraction": 0.0
                            }
                        ]
                    }
                ]
            }
        }
    })
}

#[test]
fn tier1_legacy_families_keep_most_used_and_filter_lite() {
    let view = parse_service_account("svc-1", &status_body("Me@Example.com"), None, NOW_MS)
        .unwrap();
    assert_eq!(view.agent, AgentKind::Antigravity);
    assert_eq!(view.account_label.as_deref(), Some("Me@Example.com"));
    assert_eq!(view.plan.as_deref(), Some("Google AI Pro"));
    assert_eq!(view.status, QuotaStatus::Ok);
    assert_eq!(view.windows.len(), 2);

    // BTreeMap orders "claude-gpt" before "gemini"
    assert_eq!(view.windows[0].label, "3rd-party");
    assert_eq!(view.windows[0].used_pct, Some(0.0));
    assert_eq!(view.windows[0].remaining_pct, Some(100.0));

    assert_eq!(view.windows[1].label, "Gemini");
    assert_eq!(view.windows[1].used_pct, Some(75.0));
    assert_eq!(view.windows[1].remaining_pct, Some(25.0));
    assert!(view.windows[1].resets_at_ms.is_some());
}

#[test]
fn tier1_summary_supplies_exact_5h_and_7d_windows() {
    let view = parse_service_account(
        "svc-1",
        &status_body("Me@Example.com"),
        Some(&summary_body()),
        NOW_MS,
    )
    .unwrap();
    assert_eq!(view.windows.len(), 4);
    assert_eq!(view.windows[0].label, "Gemini 7d");
    assert_eq!(view.windows[0].used_pct, Some(25.0));
    assert_eq!(view.windows[1].label, "Gemini 5h");
    assert_eq!(view.windows[1].remaining_pct, Some(100.0));
    assert_eq!(view.windows[2].label, "3rd-party 7d");
    assert_eq!(view.windows[2].used_pct, Some(80.0));
    assert_eq!(view.windows[3].label, "3rd-party 5h");
    assert_eq!(view.windows[3].used_pct, Some(50.0));
}

#[test]
fn tier2_statusline_sanitizes_private_fields_and_detects_staleness() {
    let raw = json!({
        "email": " Me@Example.com ",
        "plan_tier": "Pro",
        "cwd": "/private/secret",
        "transcript_path": "/private/transcript.jsonl",
        "conversation_id": "conv-secret",
        "quota": {
            "gemini-weekly": { "remaining_fraction": 0.9378, "reset_time": "2026-10-30T07:50:32Z" },
            "3p-5h": { "remaining_fraction": 0.25, "reset_time": "2026-10-23T13:00:00Z" },
            "bad": { "remaining_fraction": -1.0 }
        }
    });
    let clean = sanitize(&raw, "2026-10-23T08:00:00Z").unwrap();
    let encoded = clean.to_string();
    assert!(!encoded.contains("private"));
    assert!(!encoded.contains("conv-secret"));
    assert_eq!(clean["email"], "me@example.com");

    let fresh = parse_report(&clean, NOW_MS).unwrap();
    assert!(!fresh.is_stale);
    assert_eq!(fresh.view.status, QuotaStatus::Ok);
    assert_eq!(fresh.view.plan.as_deref(), Some("Pro"));
    assert_eq!(fresh.view.windows.len(), 2);

    // 5 minutes + 1 second older -> stale
    let old = sanitize(&raw, "2026-10-23T07:54:59Z").unwrap();
    let stale = parse_report(&old, NOW_MS).unwrap();
    assert!(stale.is_stale);
    assert_eq!(stale.view.status, QuotaStatus::Unavailable);
}

#[test]
fn tier3_cli_usage_parses_groups_single_group_and_refusals() {
    let view = parse_cli_usage("/u/.gemini/antigravity-cli", &cli_usage_body(), NOW_MS).unwrap();
    assert_eq!(view.windows.len(), 4);
    assert_eq!(view.windows[0].label, "Gemini 7d");
    assert_eq!(view.windows[0].used_pct, Some(25.0));
    assert_eq!(view.windows[3].label, "3rd-party 5h");
    assert_eq!(view.windows[3].used_pct, Some(100.0));
    assert_eq!(view.status, QuotaStatus::RateLimited);

    // Single group uses period-only labels ("Weekly", "5h") and rejects duplicates.
    let mut single = cli_usage_body();
    single["command"]["data"]["groups"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    let one = parse_cli_usage("/u", &single, NOW_MS).unwrap();
    assert_eq!(one.windows[0].label, "Weekly");
    assert_eq!(one.windows[1].label, "5h");

    single["command"]["data"]["groups"][0]["buckets"][1]["id"] = json!("gemini-weekly");
    assert!(parse_cli_usage("/u", &single, NOW_MS).is_err());

    // Region refusal preserves reason.
    let refused = json!({ "status": "ERROR", "error": " Not eligible in this region. " });
    let err = parse_cli_usage("/u", &refused, NOW_MS).unwrap_err();
    assert!(err.ends_with("Not eligible in this region."), "{err}");
}

#[test]
fn three_tier_orchestration_merges_supersedes_and_falls_back() {
    let cli_called = Cell::new(false);
    let fresh_report = sanitize(
        &json!({
            "email": "me@example.com",
            "plan_tier": "Pro",
            "quota": {
                "gemini-weekly": { "remaining_fraction": 0.8, "reset_time": "2026-10-30T00:00:00Z" }
            }
        }),
        "2026-10-23T07:59:00Z",
    )
    .unwrap();
    let stale_other = sanitize(
        &json!({
            "email": "work@example.com",
            "plan_tier": "Ultra",
            "quota": {
                "gemini-weekly": { "remaining_fraction": 0.5, "reset_time": "2026-10-30T00:00:00Z" }
            }
        }),
        "2026-10-23T07:00:00Z",
    )
    .unwrap();

    // Fresh CLI report supersedes legacy Tier-1 totals for same email; stale CLI yields to live Tier-1.
    let accounts = resolve_accounts(
        vec![
            ServiceReading {
                scope: "desktop".into(),
                status: status_body("Me@Example.com"),
                summary: None,
            },
            ServiceReading {
                scope: "ide".into(),
                status: status_body("work@example.com"),
                summary: None,
            },
        ],
        &[fresh_report, stale_other],
        None,
        NOW_MS,
        || {
            cli_called.set(true);
            None
        },
    );
    assert!(!cli_called.get(), "Tier 3 must not run when Tier 1 succeeded");
    assert_eq!(accounts.len(), 2);
    // Account 1 got fresh CLI exact Weekly window (20% used)
    assert_eq!(accounts[0].windows.len(), 1);
    assert_eq!(accounts[0].windows[0].label, "Weekly");
    assert_eq!(accounts[0].windows[0].used_pct, Some(20.0));
    // Account 2 kept live Tier-1 service windows (2 families) instead of stale CLI
    assert_eq!(accounts[1].windows.len(), 2);
    assert_eq!(accounts[1].status, QuotaStatus::Ok);

    // When Tiers 1 & 2 are empty, Tier 3 runs and enriches email from saved sign-in.
    let fallback_called = Cell::new(false);
    let fallback = resolve_accounts(vec![], &[], Some("cli@example.com"), NOW_MS, || {
        fallback_called.set(true);
        parse_cli_usage("/u", &cli_usage_body(), NOW_MS).ok()
    });
    assert!(fallback_called.get());
    assert_eq!(fallback.len(), 1);
    assert_eq!(fallback[0].account_label.as_deref(), Some("cli@example.com"));
}

#[test]
fn parses_cli_flags_daemon_json_and_saved_oauth_email() {
    let cmd = r#"language_server.exe --app_data_dir="antigravity-ide" --csrf_token tok-123 --extension_server_port=45678"#;
    assert_eq!(
        parse_cli_flag(cmd, "app_data_dir").as_deref(),
        Some("antigravity-ide")
    );
    assert_eq!(parse_cli_flag(cmd, "csrf_token").as_deref(), Some("tok-123"));
    assert_eq!(
        parse_cli_flag(cmd, "extension_server_port").as_deref(),
        Some("45678")
    );

    let daemon = parse_daemon_json(&json!({
        "pid": 4242,
        "httpsPort": 51234,
        "csrfToken": "secret-tok"
    }))
    .unwrap();
    assert_eq!(daemon.pid, 4242);
    assert_eq!(daemon.https_port, Some(51234));
    assert_eq!(daemon.csrf_token, "secret-tok");

    let dir = TempDir::new().unwrap();
    let oauth = dir
        .path()
        .join(".gemini")
        .join("antigravity-cli")
        .join("antigravity-oauth-token");
    std::fs::create_dir_all(oauth.parent().unwrap()).unwrap();
    std::fs::write(
        &oauth,
        json!({"token": {"access_token": "x"}, "id_token_email": "saved@example.com"}).to_string(),
    )
    .unwrap();
    let ctx = ScanContext {
        homes: vec![dir.path().to_path_buf()],
        primary_home: Some(dir.path().to_path_buf()),
        appdata: None,
        local_appdata: None,
        now_ms: NOW_MS,
        web_sessions: Default::default(),
    };
    assert_eq!(read_cli_email(&ctx).as_deref(), Some("saved@example.com"));
}
