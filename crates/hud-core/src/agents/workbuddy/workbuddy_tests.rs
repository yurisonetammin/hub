use super::copilot::auth_required_view;
use super::crypto::{
    aes_256_gcm_open, build_aad, derive_workbuddy_key, open_envelope, read_workbuddy_auth_file,
};
use super::items::{clean_title, extract_user_words};
use super::limits::{parse_beijing_reset_ms, parse_limit_hit, window_duration_seconds, window_label};
use super::resources::{parse_codebuddy_resources, parse_enterprise_usage};
use super::summary::{earliest_cycle_end, parse_workbuddy_summary, REWARD_PACKAGES};
use super::vscdb::{parse_buddy_session, read_codebuddy_vscdb, unseal_vscode_secret, KEY_CN, KEY_GLOBAL};
use super::{poll_accounts, scan};
use crate::agents::types::{QuotaStatus, ScanContext, TrackerState};
use crate::protocol::{AgentKind, SessionStatus};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{TimeZone, Utc};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn test_ctx(root: &Path) -> ScanContext {
    ScanContext {
        homes: vec![root.to_path_buf()],
        primary_home: Some(root.to_path_buf()),
        appdata: Some(root.join("AppData").join("Roaming")),
        local_appdata: Some(root.join("AppData").join("Local")),
        now_ms: 1_794_314_700_000,
        web_sessions: Default::default(),
    }
}

fn seal_wb_envelope(secret: &str, payload: &Value) -> Value {
    let (key_id, key_bytes) = derive_workbuddy_key(secret);
    let aad = build_aad(&key_id);
    let nonce = [7u8; 12];
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key_bytes).unwrap());
    let mut buf = serde_json::to_vec(payload).unwrap();
    let tag = key
        .seal_in_place_separate_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&aad),
            &mut buf,
        )
        .unwrap();
    let envelope = json!({
        "suite": 1,
        "keyId": key_id,
        "nonce": STANDARD.encode(nonce),
        "authTag": STANDARD.encode(tag.as_ref()),
        "ciphertext": STANDARD.encode(&buf),
    });
    json!({
        "$wbEncrypted": 1,
        "envelope": STANDARD.encode(envelope.to_string()),
    })
}

#[test]
fn scans_workbuddy_codebuddy_and_codebuddy_cn_sessions_and_subagents() {
    let dir = TempDir::new().unwrap();
    let wb_proj = dir.path().join(".workbuddy/projects/demo");
    let wb_sub = wb_proj.join("sess-parent/subagents");
    let cb_proj = dir.path().join(".codebuddy/projects/cb-proj");
    let cbcn_proj = dir.path().join("AppData/Roaming/CodeBuddy CN/projects/cn-proj");
    fs::create_dir_all(&wb_sub).unwrap();
    fs::create_dir_all(&cb_proj).unwrap();
    fs::create_dir_all(&cbcn_proj).unwrap();

    // Parent WorkBuddy session with providerData.usage, custom-title, and tool call.
    let parent_lines = [
        json!({
            "type": "message",
            "role": "user",
            "sessionId": "sess-parent",
            "cwd": "E:/repo/hud",
            "timestamp": 1_794_314_667_000_i64,
            "content": [{"type": "input_text", "text": "<system-reminder>ctx</system-reminder>\n<user_query>Fix workbuddy parser</user_query>"}],
            "providerData": {"agent": "desktop"}
        }),
        json!({
            "type": "topic",
            "sessionId": "sess-parent",
            "topic": "Fallback topic"
        }),
        json!({
            "type": "ai-title",
            "sessionId": "sess-parent",
            "aiTitle": "AI Generated Title"
        }),
        json!({
            "type": "custom-title",
            "sessionId": "sess-parent",
            "customTitle": "Pinned Custom Title"
        }),
        json!({
            "type": "message",
            "role": "assistant",
            "status": "completed",
            "sessionId": "sess-parent",
            "timestamp": 1_794_314_668_000_i64,
            "content": [{"type": "output_text", "text": "Done"}],
            "providerData": {
                "model": "claude-sonnet-4",
                "messageId": "msg_parent_1",
                "usage": {
                    "input_tokens": 1200,
                    "output_tokens": 300,
                    "cache_read_input_tokens": 400,
                    "cache_creation_input_tokens": 100,
                    "completion_thinking_tokens": 80
                }
            }
        }),
    ];
    fs::write(
        wb_proj.join("sess-parent.jsonl"),
        parent_lines
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join("\n")
            + "\n",
    )
    .unwrap();

    // Child subagent session with providerData.rawUsage + inclusive token accounting.
    let sub_lines = [json!({
        "type": "function_call",
        "id": "fc_1",
        "callId": "call_1",
        "name": "Read",
        "status": "completed",
        "sessionId": "sess-parent",
        "timestamp": 1_794_314_669_000_i64,
        "providerData": {
            "requestModelId": "custom-local:ollama",
            "model": "qwen3-coder",
            "traceId": "trace_sub_9",
            "rawUsage": {
                "prompt_tokens": 1000,
                "completion_tokens": 250,
                "total_tokens": 1250,
                "prompt_tokens_details": {"cached_tokens": 600},
                "reasoningTokens": 50
            }
        }
    })];
    fs::write(
        wb_sub.join("worker-a.jsonl"),
        sub_lines[0].to_string() + "\n",
    )
    .unwrap();

    // CodeBuddy session with message.usage.
    let cb_line = json!({
        "type": "message",
        "role": "assistant",
        "status": "completed",
        "sessionId": "cb-1",
        "cwd": "E:/repo/cb",
        "timestamp": 1_794_314_670_000_i64,
        "content": "ok",
        "message": {
            "model": "hunyuan-coder",
            "usage": {"input_tokens": 500, "output_tokens": 120}
        },
        "id": "item_cb_1"
    });
    fs::write(cb_proj.join("cb-1.jsonl"), cb_line.to_string() + "\n").unwrap();

    // CodeBuddy CN session with standard top-level usage.
    let cbcn_line = json!({
        "type": "message",
        "role": "assistant",
        "status": "completed",
        "sessionId": "cn-1",
        "cwd": "E:/repo/cbcn",
        "timestamp": 1_794_314_671_000_i64,
        "content": "完成",
        "model": "deepseek-v3",
        "usage": {"inputTokens": 300, "outputTokens": 90}
    });
    fs::write(cbcn_proj.join("cn-1.jsonl"), cbcn_line.to_string() + "\n").unwrap();

    let ctx = test_ctx(dir.path());
    let mut tracker = TrackerState::default();
    let out = scan(&ctx, &mut tracker);

    assert_eq!(out.sessions.len(), 4);
    let parent = out
        .sessions
        .iter()
        .find(|s| s.session_id == "workbuddy:sess-parent")
        .expect("parent session");
    assert_eq!(parent.agent, AgentKind::WorkBuddy);
    assert_eq!(parent.title_hint.as_deref(), Some("Pinned Custom Title"));
    assert_eq!(parent.client_surface.as_deref(), Some("Desktop"));
    assert_eq!(parent.subagent_count, Some(1));
    assert_eq!(parent.status, SessionStatus::Done);

    let child = out
        .sessions
        .iter()
        .find(|s| s.session_id == "workbuddy:sess-parent:subagent:worker-a")
        .expect("child subagent session");
    assert_eq!(
        child.parent_session_id.as_deref(),
        Some("workbuddy:sess-parent")
    );
    assert_eq!(child.model.as_deref(), Some("qwen3-coder"));

    // Verify usage variants & deterministic event keys.
    assert_eq!(out.usages.len(), 4);
    let u_parent = out
        .usages
        .iter()
        .find(|u| u.session_id == "workbuddy:sess-parent")
        .unwrap();
    assert_eq!(u_parent.event_key, "workbuddy:sess-parent:message:msg_parent_1");
    assert_eq!(u_parent.input_tokens, 1200);
    assert_eq!(u_parent.output_tokens, 300);
    assert_eq!(u_parent.reasoning_tokens, 80);
    assert_eq!(u_parent.cache_read_tokens, 400);
    assert_eq!(u_parent.cache_write_tokens, 100);
    assert!(!u_parent.is_local_free);

    let u_sub = out
        .usages
        .iter()
        .find(|u| u.session_id == "workbuddy:sess-parent:subagent:worker-a")
        .unwrap();
    assert_eq!(
        u_sub.event_key,
        "workbuddy:sess-parent:subagent:worker-a:trace:trace_sub_9"
    );
    assert_eq!(u_sub.input_tokens, 400); // 1000 inclusive - 600 cached
    assert_eq!(u_sub.cache_read_tokens, 600);
    assert_eq!(u_sub.output_tokens, 200); // 250 inclusive - 50 reasoning
    assert_eq!(u_sub.reasoning_tokens, 50);
    assert!(u_sub.is_local_free);
    assert_eq!(u_sub.model_provider.as_deref(), Some("ollama"));

    let u_cb = out
        .usages
        .iter()
        .find(|u| u.agent == AgentKind::CodeBuddy)
        .unwrap();
    assert_eq!(u_cb.event_key, "codebuddy:cb-1:item:item_cb_1");

    let u_cbcn = out
        .usages
        .iter()
        .find(|u| u.agent == AgentKind::CodeBuddyCn)
        .unwrap();
    assert_eq!(u_cbcn.event_key, "codebuddy_cn:cn-1:L1");
    assert_eq!(u_cbcn.input_tokens, 300);
    assert_eq!(u_cbcn.output_tokens, 90);
}

#[test]
fn parses_429_limit_hit_and_marks_session_rate_limited() {
    let msg = "当前模型已达 5 小时使用上限，将于 2026-11-10 23:00:00 重置";
    let reset_ms = parse_beijing_reset_ms(msg).unwrap();
    assert_eq!(
        reset_ms,
        Utc.with_ymd_and_hms(2026, 11, 10, 15, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
    assert_eq!(window_label("5h"), "5-hour usage limit");
    assert_eq!(window_duration_seconds("week"), 7.0 * 86_400.0);

    let err_line = json!({
        "type": "message",
        "role": "assistant",
        "status": "incomplete",
        "sessionId": "rl-1",
        "timestamp": 1_794_314_667_000_i64,
        "providerData": {
            "error": {
                "status": 429,
                "message": msg
            }
        }
    });
    let hit = parse_limit_hit(&err_line, Some(1_794_314_667_000), Some(("claude-opus-4", None)))
        .expect("429 hit");
    assert_eq!(hit.window, "5h");
    assert_eq!(hit.row_id(), "limit:claude-opus-4:5h");
    assert_eq!(hit.reset_ms, reset_ms);

    // End-to-end scan marks rate_limited = true.
    let dir = TempDir::new().unwrap();
    let wb_proj = dir.path().join(".workbuddy/projects/p1");
    fs::create_dir_all(&wb_proj).unwrap();
    let call_line = json!({
        "type": "message",
        "role": "assistant",
        "status": "completed",
        "sessionId": "rl-1",
        "timestamp": 1_794_314_660_000_i64,
        "providerData": {
            "model": "claude-opus-4",
            "usage": {"input_tokens": 10, "output_tokens": 5}
        }
    });
    fs::write(
        wb_proj.join("rl-1.jsonl"),
        format!("{call_line}\n{err_line}\n"),
    )
    .unwrap();
    let mut tracker = TrackerState::default();
    let out = scan(&test_ctx(dir.path()), &mut tracker);
    assert_eq!(out.sessions.len(), 1);
    assert!(out.sessions[0].rate_limited);
    assert_eq!(out.sessions[0].status, SessionStatus::Error);
    assert!(out.sessions[0].activity.contains("429"));
    assert!(out.sessions[0].activity.contains("claude-opus-4"));
}

#[test]
fn strips_system_reminder_unwraps_user_query_and_respects_title_precedence() {
    let wrapped = json!({
        "type": "message",
        "role": "user",
        "content": [{"type": "input_text", "text": "<system-reminder data-role=\"ctx\">os</system-reminder>\n<user_query>Build HUD</user_query>"}],
        "providerData": {"isMeta": false}
    });
    assert_eq!(
        extract_user_words(&wrapped),
        Some(("Build HUD".to_owned(), true))
    );

    let ctx_only = json!({
        "type": "message",
        "role": "user",
        "content": "<system-reminder>internal</system-reminder>\nnote"
    });
    assert_eq!(extract_user_words(&ctx_only), None);

    let stop_hook = json!({
        "type": "message",
        "role": "user",
        "content": "Stop hook feedback:\n[hook]: Keep shipping",
        "providerData": {"isMeta": true}
    });
    assert_eq!(
        extract_user_words(&stop_hook),
        Some(("Keep shipping".to_owned(), true))
    );

    assert_eq!(clean_title("(No content)"), None);
    assert_eq!(clean_title("/compact"), None);
    assert_eq!(clean_title("data:image/png;base64,abc"), None);
    assert_eq!(clean_title("<image_local_path>/tmp/a.png"), None);
    assert_eq!(clean_title("  Real Title \n line 2"), Some("Real Title".into()));
}

#[test]
fn decrypts_wb_encrypted_aes_256_gcm_envelope_and_respects_logged_out_marker() {
    let secret = "ZmFrZS1hdC1yZXN0LXNlY3JldC1rZXktNDQtY2hhcnMh";
    let (expected_id, key_bytes) = derive_workbuddy_key(secret);
    let payload = json!({
        "auth": {"accessToken": "uid-88+wb-jwt-token"},
        "account": {"uid": "uid-88", "nickname": "wb-dev", "email": "wb@example.com"}
    });
    let sealed = seal_wb_envelope(secret, &payload);

    let decrypted = open_envelope(&sealed, |id| {
        assert_eq!(id, expected_id);
        Ok(key_bytes)
    })
    .unwrap();
    assert_eq!(decrypted, payload);

    // Wrong key must fail authentication tag verification.
    let bad_key = [0xAA; 32];
    assert!(open_envelope(&sealed, |_| Ok(bad_key)).is_err());

    // Low-level AES-256-GCM vector roundtrip.
    let nonce = [1u8; 12];
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key_bytes).unwrap());
    let mut ct = b"hello workbuddy".to_vec();
    let tag = key
        .seal_in_place_separate_tag(Nonce::assume_unique_for_key(nonce), Aad::from(b"aad"), &mut ct)
        .unwrap();
    ct.extend_from_slice(tag.as_ref());
    assert_eq!(
        aes_256_gcm_open(&key_bytes, &nonce, b"aad", &ct).unwrap(),
        b"hello workbuddy"
    );

    // File reader + .logged-out marker check.
    let dir = TempDir::new().unwrap();
    let info_path = dir.path().join("workbuddy-desktop.info");
    fs::write(&info_path, sealed.to_string()).unwrap();
    let auth = read_workbuddy_auth_file(&info_path, |_| Ok(key_bytes))
        .unwrap()
        .expect("decrypted auth");
    assert_eq!(auth.access_token, "wb-jwt-token");
    assert_eq!(auth.uid.as_deref(), Some("uid-88"));
    assert_eq!(auth.email.as_deref(), Some("wb@example.com"));

    let marker = dir.path().join("workbuddy-desktop.info.logged-out");
    fs::write(&marker, "").unwrap();
    assert!(read_workbuddy_auth_file(&info_path, |_| Ok(key_bytes))
        .unwrap()
        .is_none());
}

#[test]
fn reads_codebuddy_and_codebuddy_cn_vscdb_credentials() {
    let dir = TempDir::new().unwrap();
    let cb_db = dir.path().join("cb.vscdb");
    let cbcn_db = dir.path().join("cbcn.vscdb");

    let write_db = |path: &Path, key: &str, val: &str| {
        let conn = Connection::open(path).unwrap();
        conn.execute("CREATE TABLE ItemTable(key TEXT PRIMARY KEY, value TEXT)", [])
            .unwrap();
        conn.execute("INSERT INTO ItemTable VALUES (?1, ?2)", [key, val])
            .unwrap();
    };

    write_db(
        &cb_db,
        KEY_GLOBAL,
        &json!({"type": "Buffer", "data": b"v10-cb".to_vec()}).to_string(),
    );
    write_db(
        &cbcn_db,
        KEY_CN,
        &json!({"type": "Buffer", "data": b"v10-cn".to_vec()}).to_string(),
    );

    let cb = read_codebuddy_vscdb(&cb_db, false, true, |bytes| {
        assert_eq!(bytes, b"v10-cb");
        Ok(json!({
            "auth": {"accessToken": "u1+cb-jwt"},
            "account": {"uid": "u1", "nickname": "cb-global"}
        })
        .to_string())
    })
    .unwrap()
    .unwrap();
    assert_eq!(cb.access_token, "cb-jwt");
    assert_eq!(cb.uid.as_deref(), Some("u1"));

    let cbcn = read_codebuddy_vscdb(&cbcn_db, true, true, |bytes| {
        assert_eq!(bytes, b"v10-cn");
        Ok(json!({
            "auth": {"accessToken": "u2+cbcn-jwt"},
            "account": {"uid": "u2", "enterpriseId": "ent-9"}
        })
        .to_string())
    })
    .unwrap()
    .unwrap();
    assert_eq!(cbcn.access_token, "cbcn-jwt");
    assert_eq!(cbcn.enterprise_id.as_deref(), Some("ent-9"));

    // Plaintext JSON inside Buffer falls back cleanly if unsealer fails.
    let plain_buf = json!({"type": "Buffer", "data": br#"{"token":"raw-tok"}"#.to_vec()}).to_string();
    let unsealed = unseal_vscode_secret(&plain_buf, |_| Err("locked".into())).unwrap();
    let parsed = parse_buddy_session(&serde_json::from_str(&unsealed).unwrap()).unwrap();
    assert_eq!(parsed.access_token, "raw-tok");
}

#[test]
fn parses_official_workbuddy_codebuddy_and_enterprise_quota_responses() {
    let now = Utc.with_ymd_and_hms(2026, 11, 26, 10, 0, 0).unwrap();

    // 1. WorkBuddy summary (plan + bonus/benefit credits + cycle reset).
    let summary = json!({
        "SubscriptionPackageName": "Pro",
        "Packages": [
            {"CapacityUnit": "credits", "CycleTotalCapacity": "1000", "CycleRemainCapacity": "250"},
            {"CapacityUnit": "minutes", "CycleTotalCapacity": "60", "CycleRemainCapacity": "60"}
        ],
        "CreditGroups": [
            {"Kind": "benefit", "CapacityUnit": "credits", "CycleTotalCapacity": "200", "CycleRemainCapacity": "150"}
        ]
    });
    let paid_page = json!({
        "Accounts": [
            {"CapacityUnit": "credits", "CycleEndTime": "2099-12-31 23:59:59"}
        ]
    });
    let reset = earliest_cycle_end(&paid_page, false, now).unwrap();
    assert_eq!(reset.to_rfc3339(), "2099-12-31T16:00:00+00:00");

    let free_page = json!({
        "Accounts": [
            {"CapacityUnit": "credits", "PackageCode": REWARD_PACKAGES[0], "CycleEndTime": "2098-01-01 00:00:00"},
            {"CapacityUnit": "credits", "PackageCode": "TCACA_code_001_PqouKr6QWV", "CycleEndTime": "2099-01-01 00:00:00"}
        ]
    });
    let free_reset = earliest_cycle_end(&free_page, true, now).unwrap();
    assert_eq!(free_reset.to_rfc3339(), "2098-12-31T16:00:01+00:00");

    let wb_quota = parse_workbuddy_summary(
        &summary,
        Some("wb@example.com".into()),
        Some(reset.timestamp_millis()),
        now.timestamp_millis(),
    )
    .unwrap();
    assert_eq!(wb_quota.status, QuotaStatus::Ok);
    assert_eq!(wb_quota.plan.as_deref(), Some("Pro"));
    assert_eq!(wb_quota.balance, Some(400.0)); // 250 plan + 150 bonus
    assert_eq!(wb_quota.windows.len(), 2);
    assert_eq!(wb_quota.windows[0].label, "Plan credits");
    assert_eq!(wb_quota.windows[0].used_pct, Some(75.0));
    assert_eq!(wb_quota.windows[0].resets_at_ms, Some(reset.timestamp_millis()));
    assert_eq!(wb_quota.windows[1].label, "Bonus credits");
    assert_eq!(wb_quota.windows[1].used, Some(50.0));
    assert_eq!(wb_quota.windows[1].limit, Some(200.0));

    // 2. CodeBuddy personal resources.
    let cb_data = json!({
        "Response": {"Data": {"Accounts": [
            {
                "PackageCode": "TCACA_code_009_0XmEQc2xOf",
                "CycleCapacitySizePrecise": "9999",
                "CycleCapacityRemainPrecise": "9999"
            },
            {
                "PackageCode": "TCACA_code_002_AkiJS3ZHF5",
                "PackageName": "CodeBuddy Pro",
                "CycleCapacitySizePrecise": "1000",
                "CycleCapacityRemainPrecise": "750",
                "CycleEndTime": "2099-12-31 23:59:59"
            }
        ]}}
    });
    let cb_quota =
        parse_codebuddy_resources(AgentKind::CodeBuddy, &cb_data, Some("cb@example.com".into()), now)
            .unwrap();
    assert_eq!(cb_quota.plan.as_deref(), Some("CodeBuddy Pro"));
    assert_eq!(cb_quota.balance, Some(750.0));
    assert_eq!(cb_quota.windows[0].used_pct, Some(25.0));
    assert_eq!(cb_quota.windows[0].limit, Some(1000.0));

    // 3. CodeBuddy CN enterprise usage.
    let ent_data = json!({
        "limitNum": 2000,
        "usedNum": 500,
        "cycleEndTime": "2099-06-30 23:59:59"
    });
    let ent_quota =
        parse_enterprise_usage(AgentKind::CodeBuddyCn, &ent_data, Some("cn@corp".into()), now)
            .unwrap();
    assert_eq!(ent_quota.plan.as_deref(), Some("Enterprise"));
    assert_eq!(ent_quota.windows[0].used_pct, Some(25.0));
    assert_eq!(ent_quota.windows[0].limit, Some(2000.0));

    // 4. Missing local token returns AuthRequired referencing www.workbuddy.cn.
    let dir = TempDir::new().unwrap();
    fs::create_dir_all(dir.path().join(".workbuddy")).unwrap();
    let accounts = poll_accounts(&test_ctx(dir.path()));
    let wb_auth = accounts
        .iter()
        .find(|a| a.agent == AgentKind::WorkBuddy)
        .expect("WorkBuddy AuthRequired view");
    assert_eq!(wb_auth.status, QuotaStatus::AuthRequired);
    assert!(wb_auth
        .note
        .as_deref()
        .unwrap_or("")
        .contains("www.workbuddy.cn"));

    let explicit = auth_required_view(
        AgentKind::WorkBuddy,
        "Please sign in at www.workbuddy.cn".into(),
        now.timestamp_millis(),
    );
    assert_eq!(explicit.status, QuotaStatus::AuthRequired);

    // 5. ScanContext web_session helper matches provider@host keys cleanly.
    let mut wb_ctx = test_ctx(dir.path());
    assert!(wb_ctx.web_session("workbuddy", "www.workbuddy.cn").is_none());
    wb_ctx.web_sessions.insert(
        "workbuddy@www.workbuddy.cn".into(),
        crate::agents::crypto::WebSession {
            host: "www.workbuddy.cn".into(),
            cookie: "wb_sid=123".into(),
            user_agent: crate::agents::crypto::WEB_USER_AGENT.into(),
        },
    );
    assert_eq!(
        wb_ctx
            .web_session("workbuddy", "www.workbuddy.cn")
            .map(|s| s.cookie.as_str()),
        Some("wb_sid=123")
    );

    // 6. CodeBuddy vscdb accepts SQLite BLOB values, and WorkBuddy summary accepts CreditGroups without Packages.
    let cb_db = dir.path().join("cb_blob.vscdb");
    {
        let conn = rusqlite::Connection::open(&cb_db).unwrap();
        conn.execute("CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value BLOB)", [])
            .unwrap();
        conn.execute(
            "INSERT INTO ItemTable VALUES (?1, ?2)",
            rusqlite::params![super::vscdb::KEY_GLOBAL, br#"{"accessToken":"u1+jwt-blob"}"#.as_slice()],
        )
        .unwrap();
    }
    let cb_auth = super::vscdb::read_codebuddy_vscdb(&cb_db, false, false, |_| Err("unused".into()))
        .unwrap()
        .expect("BLOB CodeBuddy auth");
    assert_eq!(cb_auth.access_token, "jwt-blob");

    let no_pkg = super::summary::parse_workbuddy_summary(
        &json!({
            "TotalCredits": 80.0,
            "CreditGroups": [{ "CapacityUnit": "credits", "Kind": "plan", "CycleTotalCapacity": 100.0, "CycleRemainCapacity": 80.0 }]
        }),
        None,
        None,
        now.timestamp_millis(),
    )
    .unwrap();
    assert_eq!(no_pkg.balance, Some(80.0));
    assert!((no_pkg.windows[0].used_pct.unwrap() - 20.0).abs() < 1e-6);
}
