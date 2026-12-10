use super::*;
use crate::agents::types::{QuotaStatus, ScanContext, TrackerState};
use crate::protocol::AgentKind;
use rusqlite::Connection;
use serde_json::json;
use std::fs;
use tempfile::TempDir;

fn test_ctx(home: &std::path::Path) -> ScanContext {
    ScanContext {
        homes: vec![home.to_path_buf()],
        primary_home: Some(home.to_path_buf()),
        appdata: Some(home.join("AppData/Roaming")),
        local_appdata: Some(home.join("AppData/Local")),
        now_ms: 1_795_000_000_000,
        web_sessions: Default::default(),
    }
}

#[test]
fn devin_sqlite_and_protobuf_status_cache() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("sessions.db");
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute(
            "CREATE TABLE sessions (id TEXT, title TEXT, working_directory TEXT)",
            [],
        )
        .unwrap();
        conn.execute(
            "CREATE TABLE message_nodes (row_id INTEGER, session_id TEXT, created_at TEXT, chat_message TEXT)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sessions VALUES ('s1', 'Fix login', 'E:/repo/app')",
            [],
        )
        .unwrap();
        let msg = json!({
            "message_id": "m1",
            "metadata": {
                "request_id": "req-1",
                "generation_model": "claude-sonnet-4",
                "created_at": "2026-11-26T10:00:00Z",
                "metrics": {
                    "input_tokens": 1200,
                    "output_tokens": 300,
                    "cache_read_tokens": 500,
                    "cache_creation_tokens": 100,
                    "total_time_ms": 1450
                }
            }
        });
        conn.execute(
            "INSERT INTO message_nodes VALUES (1, 's1', '2026-11-26T10:00:00Z', ?1)",
            [msg.to_string()],
        )
        .unwrap();
    }
    let mut tracker = TrackerState::default();
    let mut out = ScanOutput::default();
    devin::scan_sessions_db(&db_path, &mut tracker, &mut out);
    assert_eq!(out.sessions.len(), 1);
    assert_eq!(out.sessions[0].session_id, "devin:s1");
    assert_eq!(out.sessions[0].last_duration_ms, Some(1450));
    assert_eq!(out.usages.len(), 1);
    assert_eq!(out.usages[0].event_key, "devin:devin:s1:req-1");
    assert_eq!(out.usages[0].input_tokens, 1200);
    assert_eq!(out.usages[0].output_tokens, 300);

    // Protobuf user_status cache decoding
    fn varint(mut n: u64, buf: &mut Vec<u8>) {
        loop {
            let b = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 { buf.push(b); return; }
            buf.push(b | 0x80);
        }
    }
    fn field_bytes(f: u64, v: &[u8], buf: &mut Vec<u8>) {
        varint((f << 3) | 2, buf);
        varint(v.len() as u64, buf);
        buf.extend_from_slice(v);
    }
    fn field_num(f: u64, v: u64, buf: &mut Vec<u8>) {
        varint(f << 3, buf);
        varint(v, buf);
    }
    let mut plan = Vec::new();
    field_bytes(2, b"Pro", &mut plan);
    let mut sub = Vec::new();
    field_bytes(1, &plan, &mut sub);
    field_num(14, 42, &mut sub);
    field_num(17, 1_800_000_000, &mut sub);
    field_num(18, 1_800_604_800, &mut sub);
    let mut root = Vec::new();
    field_bytes(7, b"dev@example.com", &mut root);
    field_bytes(13, &sub, &mut root);
    use base64::Engine;
    let payload_b64 = base64::engine::general_purpose::STANDARD.encode(&root);
    let view = devin::parse_user_status_json(
        &json!({ "payload": payload_b64, "fetched_at_secs": 1_795_000_000.0 }),
        1_795_000_000_000,
    )
    .unwrap();
    assert_eq!(view.plan.as_deref(), Some("Pro"));
    assert_eq!(view.windows[0].used_pct, Some(58.0));
    assert_eq!(view.windows[0].remaining_pct, Some(42.0));
    assert_eq!(view.windows[1].used_pct, Some(100.0));
    assert!(matches!(view.status, QuotaStatus::RateLimited));
}

#[test]
fn droid_settings_custom_model_and_limits() {
    let dir = TempDir::new().unwrap();
    let sess_dir = dir.path().join(".factory/sessions/proj");
    fs::create_dir_all(&sess_dir).unwrap();
    fs::write(
        sess_dir.join("abc.jsonl"),
        format!("{}\n", json!({ "type": "session_start", "title": "Refactor CLI", "cwd": "E:/repo", "parentSessionId": "root1" })),
    )
    .unwrap();
    fs::write(
        sess_dir.join("abc.settings.json"),
        json!({
            "model": "custom:Claude-Opus-4.5-Thinking-[Anthropic]-0",
            "tokenUsage": { "inputTokens": 400, "outputTokens": 120, "thinkingTokens": 80, "cacheReadTokens": 50, "cacheCreationTokens": 20 }
        })
        .to_string(),
    )
    .unwrap();
    let ctx = test_ctx(dir.path());
    let mut tracker = TrackerState::default();
    let out = droid::scan(&ctx, &mut tracker);
    assert_eq!(out.sessions.len(), 1);
    assert_eq!(out.sessions[0].model.as_deref(), Some("claude-opus-4.5-thinking"));
    assert_eq!(out.sessions[0].parent_session_id.as_deref(), Some("droid:root1"));
    assert_eq!(out.usages[0].reasoning_tokens, 80);

    assert_eq!(droid::parse_dotenv_key("# comment\nexport FACTORY_API_KEY='fk-123'\n").as_deref(), Some("fk-123"));
    let quota = droid::parse_limits_response(
        &json!({
            "limits": { "standard": { "fiveHour": { "usedPercent": 35.5, "secondsRemaining": 3600 } } },
            "extraUsageBalanceCents": 1250
        }),
        1_795_000_000_000,
    )
    .unwrap();
    assert_eq!(quota.windows.len(), 1);
    assert_eq!(quota.balance, Some(12.5));
}

#[test]
fn hermes_sqlite_and_nous_account_parse() {
    let dir = TempDir::new().unwrap();
    let prof_dir = dir.path().join(".hermes/profiles/work");
    fs::create_dir_all(&prof_dir).unwrap();
    let db = prof_dir.join("state.db");
    {
        let conn = Connection::open(&db).unwrap();
        conn.execute(
            "CREATE TABLE sessions (id TEXT, started_at REAL, title TEXT, cwd TEXT, model TEXT, billing_provider TEXT, billing_base_url TEXT, input_tokens INT, output_tokens INT, cache_read_tokens INT, cache_write_tokens INT, ended_at REAL, last_activity_at REAL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sessions VALUES ('s1', 1795000000, 'Build API', 'E:/api', 'qwen3:32b', 'ollama', 'http://localhost:11434/v1', 500, 150, 0, 0, NULL, 1795000050)",
            [],
        )
        .unwrap();
    }
    let ctx = test_ctx(dir.path());
    let mut tracker = TrackerState::default();
    let out = hermes::scan(&ctx, &mut tracker);
    assert_eq!(out.sessions.len(), 1);
    assert_eq!(out.sessions[0].session_id, "hermes:work:s1");
    assert!(out.usages[0].is_local_free);

    let acct = hermes::parse_nous_account(
        &json!({
            "user": { "email": "u@nous.ai" },
            "subscription": { "monthly_credits": 100.0, "credits_remaining": 70.0, "plan_name": "Pro" },
            "purchased_credits_remaining": 15.0
        }),
        1_795_000_000_000,
    )
    .unwrap();
    assert_eq!(acct.status, QuotaStatus::Ok);
    assert_eq!(acct.windows[0].used_pct, Some(30.0));
    assert_eq!(acct.balance, Some(15.0));
}

#[test]
fn pi_oh_my_pi_and_openclaw_transcripts() {
    let dir = TempDir::new().unwrap();
    let omp_dir = dir.path().join(".omp/agent/sessions");
    fs::create_dir_all(&omp_dir).unwrap();
    let omp_log = omp_dir.join("s1.jsonl");
    let lines = [
        json!({"type":"session","id":"omp1","cwd":"E:/omp","title":"OMP Task","timestamp":1_795_000_000_000i64,"parentSession":"root"}),
        // Copied entry older than header - 1000ms must be skipped
        json!({"type":"message","id":"old","timestamp":1_794_999_990_000i64,"message":{"role":"assistant","model":"claude-sonnet-4","provider":"anthropic","usage":{"input":999,"output":999,"cacheRead":0,"cacheWrite":0}}}),
        json!({"type":"message","id":"new","timestamp":1_795_000_005_000i64,"message":{"role":"assistant","model":"claude-sonnet-4","provider":"anthropic","responseId":"r-9","usage":{"input":100,"output":40,"cacheRead":20,"cacheWrite":10}}}),
    ];
    fs::write(&omp_log, lines.iter().map(|v| format!("{v}\n")).collect::<String>()).unwrap();

    let oc_dir = dir.path().join(".openclaw/agents/coder/sessions");
    fs::create_dir_all(&oc_dir).unwrap();
    let oc_log = oc_dir.join("oc1.jsonl");
    let oc_lines = [
        json!({"type":"session","cwd":"E:/oc"}),
        // Mirror must be skipped
        json!({"type":"message","id":"skip1","timestamp":1_795_000_001_000i64,"message":{"role":"assistant","provider":"openclaw","model":"delivery-mirror","usage":{"input":50,"output":50}}}),
        json!({"type":"message","id":"m1","timestamp":1_795_000_002_000i64,"message":{"role":"assistant","provider":"anthropic","model":"claude-sonnet-4","responseId":"oc-r1","usage":{"input":200,"output":80,"cacheRead":30,"cacheWrite":5}}}),
    ];
    fs::write(&oc_log, oc_lines.iter().map(|v| format!("{v}\n")).collect::<String>()).unwrap();

    let ctx = test_ctx(dir.path());
    let mut tracker = TrackerState::default();
    let pi_out = pi::scan(&ctx, &mut tracker);
    assert_eq!(pi_out.sessions.len(), 1);
    assert_eq!(pi_out.sessions[0].agent, AgentKind::OhMyPi);
    assert_eq!(pi_out.usages.len(), 1);
    assert_eq!(pi_out.usages[0].input_tokens, 100);

    let oc_out = openclaw::scan(&ctx, &mut tracker);
    assert_eq!(oc_out.sessions.len(), 1);
    assert_eq!(oc_out.usages.len(), 1);
    assert_eq!(oc_out.usages[0].input_tokens, 200);
}

#[test]
fn plans_relays_discovery_and_balance_parsers() {
    let dir = TempDir::new().unwrap();
    let settings = dir.path().join("settings.json");
    fs::write(
        &settings,
        json!({ "env": { "ANTHROPIC_BASE_URL": "https://relay.example.com/v1", "ANTHROPIC_AUTH_TOKEN": "sk-relay" } }).to_string(),
    )
    .unwrap();
    let target = plans_relays::discover_relay_from_claude_settings(&settings).unwrap();
    assert_eq!(target.host, "relay.example.com");
    assert!(plans_relays::relay_origin("https://api.anthropic.com").is_none());
    assert!(plans_relays::relay_origin("http://localhost:11434").is_none());

    let or = plans_relays::parse_openrouter_credits(
        &json!({ "data": { "total_credits": 25.0, "total_usage": 5.5 } }),
        AgentKind::OpenCode,
        1_795_000_000_000,
    )
    .unwrap();
    assert_eq!(or.balance, Some(19.5));

    let na = plans_relays::parse_new_api_balance(
        &json!({ "quota_per_unit": 500_000.0, "quota_display_type": "CNY", "usd_exchange_rate": 7.2, "system_name": "MyRelay" }),
        &json!({ "data": { "total_available": 1_000_000.0 } }),
        "relay.example.com",
        AgentKind::ClaudeCode,
        1_795_000_000_000,
    )
    .unwrap();
    assert_eq!(na.provider, "MyRelay");
    assert_eq!(na.balance_currency.as_deref(), Some("CNY"));
    assert!((na.balance.unwrap() - 14.4).abs() < 1e-6);

    let sub = plans_relays::parse_sub2api_usage(
        &json!({ "remaining": 8.75, "unit": "usd" }),
        "sub.example.com",
        AgentKind::Codex,
        1_795_000_000_000,
    )
    .unwrap();
    assert_eq!(sub.balance, Some(8.75));
}

#[test]
fn deepseek_trae_qoder_zcode_kimi_qwen_parsers() {
    let now = 1_795_000_000_000i64;
    let dir = TempDir::new().unwrap();

    // 1. DeepSeek transcript + balance
    let dsh_file = dir.path().join(".dsh/sessions/ds1.jsonl");
    fs::create_dir_all(dsh_file.parent().unwrap()).unwrap();
    let ds_lines = [
        json!({"type":"session","sessionId":"ds1","cwd":"E:/ds","version":4}),
        json!({"type":"user/message","content":"Fix parser"}),
        json!({"type":"assistant/message","id":"msg1","timestamp":now,"model":"deepseek-reasoner","durationMs":1100,"usage":{"inputTokens":400,"outputTokens":100,"reasoningTokens":60,"cacheReadTokens":50}}),
    ];
    fs::write(&dsh_file, ds_lines.iter().map(|v| format!("{v}\n")).collect::<String>()).unwrap();
    let mut tracker = TrackerState::default();
    let mut out = ScanOutput::default();
    deepseek::scan_session_file(&dsh_file, &mut tracker, now, &mut out);
    assert_eq!(out.sessions.len(), 1);
    let ds_bal = deepseek::parse_balance_json(
        &json!({"is_available": true, "balance_infos": [{"currency": "CNY", "total_balance": "42.50"}]}),
        now,
    )
    .unwrap();
    assert_eq!(ds_bal.balance, Some(42.5));

    // 2. TRAE storage auth + entitlement
    let auth = trae_auth::parse_storage_auth(&json!({
        "iCubeAuthInfo://icube.cloudide": json!({"token":"tok123","account":{"email":"t@trae.ai"}}).to_string()
    }))
    .unwrap();
    let trae_q = trae_auth::parse_entitlement_response(
        AgentKind::Trae, "trae", "TRAE", &auth,
        &json!({"data": {"is_credits_billing": true, "user_entitlement_pack_list": [{"entitlement_base_info": {"product_type": 1, "quota": {"basic_usage_limit": 600.0}}, "usage": {"basic_usage_amount": 150.0}}]}}),
        now,
    )
    .unwrap();
    assert_eq!(trae_q.windows.len(), 1);
    assert!((trae_q.windows[0].used_pct.unwrap() - 25.0).abs() < 1e-6);

    // 3. Qoder usage
    let qoder_q = qoder_parse::parse_qoder_usage(
        AgentKind::Qoder, "qoder", "Qoder", Some("q@qoder.com".into()),
        &json!({"result": {"qoderUsage": {"usedCredits": 40.0, "totalCredits": 200.0, "planName": "Pro"}}}),
        now,
    )
    .unwrap();
    assert_eq!(qoder_q.plan.as_deref(), Some("Pro"));
    assert_eq!(qoder_q.windows[0].used_pct, Some(20.0));

    // 4. ZCode SQLite + balance
    let zdb = dir.path().join("zcode.sqlite");
    {
        let conn = Connection::open(&zdb).unwrap();
        conn.execute("CREATE TABLE sessions (id TEXT, title TEXT, cwd TEXT, parent_session_id TEXT)", []).unwrap();
        conn.execute("CREATE TABLE model_usage (id TEXT, session_id TEXT, model_id TEXT, started_at TEXT, completed_at TEXT, input_tokens INT, output_tokens INT, reasoning_tokens INT, cache_read_input_tokens INT, cache_creation_input_tokens INT, computed_total_tokens INT)", []).unwrap();
        conn.execute("INSERT INTO sessions VALUES ('zs1', 'ZCode task', 'E:/zc', NULL)", []).unwrap();
        conn.execute("INSERT INTO model_usage VALUES ('u1', 'zs1', 'glm-4.5', '2026-11-26T10:00:00Z', '2026-11-26T10:00:02Z', 300, 90, 20, 40, 0, 450)", []).unwrap();
    }
    let mut zout = ScanOutput::default();
    zcode::scan_zcode_db(&zdb, &mut tracker, &mut zout);
    assert_eq!(zout.sessions.len(), 1);
    let zb = zcode_auth::parse_zcode_balance(
        &json!({"success": true, "data": {"balance": 88.0, "plans": [{"status": "active", "name": "Pro", "used": 10.0, "total": 100.0}]}}),
        Some("z@z.ai".into()),
        now,
    )
    .unwrap();
    assert_eq!(zb.balance, Some(88.0));

    // 5. Kimi usage + Moonshot balance
    let ku = kimi::parse_kimi_usage(
        &json!({"plan": "Coding", "limits": [{"window": {"duration": 300}, "detail": {"limit": 100.0, "used": 25.0}}]}),
        now,
    )
    .unwrap();
    assert_eq!(ku.windows[0].label, "5h");
    let mb = kimi::parse_moonshot_balance(&json!({"data": {"available_balance": 19.8}}), now).unwrap();
    assert_eq!(mb.balance, Some(19.8));

    // 6. Qwen OAuth
    let qw = qwen::parse_qwen_oauth(&json!({"access_token": "qt-1", "expiry_date": now + 3_600_000}), now).unwrap();
    assert_eq!(qw.agent, AgentKind::Qwen);
    assert_eq!(qw.status, QuotaStatus::Ok);
}

#[test]
fn minimax_glm_ark_grok_copilot_cline_goose_parsers() {
    let now = 1_795_000_000_000i64;

    // 7. MiniMax
    let mm = minimax::parse_minimax_remains(
        &json!({
            "base_resp": {"status_code": 0},
            "plan_name": "MiniMax M2",
            "model_remains": [{"model_name": "MiniMax-M2", "current_interval_total_count": 100.0, "current_interval_usage_count": 60.0}]
        }),
        AgentKind::MiniMax,
        "minimax:test",
        now,
    )
    .unwrap();
    assert_eq!(mm.status, QuotaStatus::Ok);
    assert!(!mm.windows.is_empty());

    // 8. GLM + Ark
    let glm_q = glm_ark::parse_glm_quota(
        &json!({"success": true, "code": 200, "data": {"limits": [{"type": "TOKENS_LIMIT", "unit": 3, "number": 5, "percentage": 40.0}]}}),
        "glm:test",
        now,
    )
    .unwrap();
    assert_eq!(glm_q.agent, AgentKind::Glm);
    let ark_q = glm_ark::parse_ark_usage(
        &json!({"viewer": {"auth_method": "none"}, "items": []}),
        now,
    )
    .unwrap();
    assert_eq!(ark_q.status, QuotaStatus::AuthRequired);

    // 9. Grok CLI updates
    let mut tracker = TrackerState::default();
    let mut gout = ScanOutput::default();
    let glines = vec![(
        1u64,
        json!({
            "method": "session/update",
            "params": {
                "sessionId": "g1",
                "_meta": {"agentTimestampMs": now, "cwd": "E:/grok", "modelId": "grok-3"},
                "update": {"sessionUpdate": "usage_update", "usage": {"inputTokens": 500, "outputTokens": 120, "cacheReadTokens": 100}}
            }
        })
        .to_string(),
    )];
    grok::parse_grok_updates(&glines, "g1", &mut tracker, &mut gout);
    assert_eq!(gout.sessions.len(), 1);

    // 10. Copilot quota
    let cop = copilot::parse_copilot_quota(
        &json!({
            "copilot_plan": "pro",
            "quota_snapshots": { "premium_interactions": { "entitlement": 300.0, "remaining": 210.0, "percent_remaining": 70.0 } }
        }),
        Some("gh-user".into()),
        now,
    )
    .unwrap();
    assert_eq!(cop.windows[0].label, "Premium requests");
    assert!((cop.windows[0].used_pct.unwrap() - 30.0).abs() < 1e-6);

    // 11. Cline / Roo Code
    let dir = TempDir::new().unwrap();
    let cline_dir = dir.path().join("task1");
    fs::create_dir_all(&cline_dir).unwrap();
    let cline_msg = cline_dir.join("task1.messages.json");
    fs::write(
        &cline_msg,
        json!({
            "sessionId": "task1",
            "messages": [
                {"role": "user", "ts": now - 2_000, "content": "Fix tests"},
                {"role": "assistant", "id": "m1", "ts": now, "modelInfo": {"id": "claude-sonnet-4", "provider": "anthropic"}, "metrics": {"inputTokens": 250, "outputTokens": 75, "reasoningTokens": 10, "cacheReadTokens": 30, "cacheWriteTokens": 10}}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let mut cout = ScanOutput::default();
    cline_roo::parse_cline_v4_session(&cline_msg, &mut tracker, &mut cout);
    assert_eq!(cout.sessions.len(), 1);
    assert_eq!(cout.usages.len(), 1);

    // 12. Goose SQLite
    let conn = Connection::open_in_memory().unwrap();
    conn.execute(
        "CREATE TABLE sessions (id TEXT, name TEXT, working_dir TEXT, model_config_json TEXT, updated_at TEXT, input_tokens INT, output_tokens INT)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO sessions VALUES ('gs1', 'Goose run', 'E:/goose', '{\"model_name\":\"claude-sonnet-4\"}', '2026-11-26T10:00:00Z', 400, 120)",
        [],
    )
    .unwrap();
    let goose_out = goose::read_goose_conn(&conn, now).unwrap();
    assert_eq!(goose_out.sessions.len(), 1);
    assert_eq!(goose_out.sessions[0].agent, AgentKind::Goose);

    // Integration: eco::scan runs all 18 modules cleanly against an empty temp home
    let empty_ctx = test_ctx(dir.path());
    let _ = scan(&empty_ctx, &mut tracker);
}

#[test]
fn p1_auth_decryption_multi_dir_and_quota_parsers() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};

    // 1. TRAE multi-dir fallback: first dir ("Trae") missing, second ("TRAE") present
    let dir = TempDir::new().unwrap();
    let appdata = dir.path().join("AppData/Roaming");
    let trae_storage = appdata.join("TRAE/User/globalStorage/storage.json");
    fs::create_dir_all(trae_storage.parent().unwrap()).unwrap();
    fs::write(
        &trae_storage,
        json!({
            "iCubeAuthInfo://icube.cloudide": {
                "token": "trae-jwt-1",
                "account": { "userId": "u-tr", "email": "tr@example.com" }
            }
        })
        .to_string(),
    )
    .unwrap();
    let auth = trae_auth::read_local_auth(&appdata, &trae_auth::GLOBAL).expect("TRAE fallback");
    assert_eq!(auth.token, "trae-jwt-1");
    assert_eq!(auth.email.as_deref(), Some("tr@example.com"));
    assert!(trae::decrypt_byte_crypto("not-valid-cipher").is_none());

    // 2. ZCode enc:v1: decryption + ZCode 4.0 data.balances array parsing
    let home = dir.path();
    let creds_path = home.join(".zcode/v2/credentials.json");
    fs::create_dir_all(creds_path.parent().unwrap()).unwrap();
    let ctx = test_ctx(home);
    let key = zcode_auth::key_from_secret("unit-test-zcode-secret");
    std::env::set_var("ZCODE_CREDENTIAL_SECRET", "unit-test-zcode-secret");
    let nonce_bytes = [9u8; 12];
    let mut buf = b"jwt-secret-token".to_vec();
    let less_safe = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key).unwrap());
    let tag = less_safe
        .seal_in_place_separate_tag(Nonce::assume_unique_for_key(nonce_bytes), Aad::empty(), &mut buf)
        .unwrap();
    let enc_v1 = format!(
        "enc:v1:{}.{}.{}",
        URL_SAFE_NO_PAD.encode(nonce_bytes),
        URL_SAFE_NO_PAD.encode(tag.as_ref()),
        URL_SAFE_NO_PAD.encode(&buf)
    );
    let opened = zcode_auth::open_credential_value(&enc_v1, &creds_path, &ctx).unwrap();
    assert_eq!(opened, "jwt-secret-token");
    std::env::remove_var("ZCODE_CREDENTIAL_SECRET");

    let zb4 = zcode_auth::parse_zcode_balance(
        &json!({
            "success": true,
            "data": {
                "plans": [{ "name": "Pro", "status": "active" }],
                "balances": [{
                    "name": "5h", "total_units": 200.0, "used_units": 50.0, "period_end": 1893456000
                }]
            }
        }),
        Some("zc@example.com".into()),
        1_795_000_000_000,
    )
    .unwrap();
    assert_eq!(zb4.windows.len(), 1);
    assert!((zb4.windows[0].used_pct.unwrap() - 25.0).abs() < 1e-6);

    // 3. Grok Bot GetSandUsageStatus parsing
    let gb = grok_weekly::parse_sand_usage_status(
        &json!({
            "usagePercent": 15.0,
            "hasNonZeroIncludedLimit": true,
            "nextResetTimestampUtc": "2099-01-01T00:00:00Z",
            "isUnified": true,
            "cursorPlanName": "SuperGrok"
        }),
        Some(&json!({ "spendLimitUsage": { "individualLimit": 2000.0, "individualUsed": 400.0 } })),
        "auth0|user_123",
        Some("gb@example.com".into()),
        1_795_000_000_000,
    )
    .unwrap();
    assert_eq!(gb.plan.as_deref(), Some("SuperGrok"));
    assert_eq!(gb.windows.len(), 2);
    assert!((gb.windows[0].used_pct.unwrap() - 15.0).abs() < 1e-6);
    assert!((gb.windows[1].used_pct.unwrap() - 20.0).abs() < 1e-6);

    // 4. Cline expired token maps to Unavailable rather than AuthRequired
    let cline_settings = home.join(".cline/data/settings/providers.json");
    fs::create_dir_all(cline_settings.parent().unwrap()).unwrap();
    fs::write(
        &cline_settings,
        json!({
            "providers": {
                "cline": {
                    "settings": {
                        "auth": {
                            "accessToken": "tok-1",
                            "expiresAt": 1_000_i64,
                            "accountId": "acct-1"
                        }
                    }
                }
            }
        })
        .to_string(),
    )
    .unwrap();
    let cline_res = cline_roo::poll_accounts(&ctx);
    assert_eq!(cline_res.len(), 1);
    assert_eq!(cline_res[0].status, QuotaStatus::Unavailable);

    // 5. Qoder totalQuota.quotaSummary + orgResourcePackage + SQLite BLOB read
    let qoder_summary = qoder_parse::parse_qoder_usage(
        AgentKind::Qoder,
        "qoder",
        "Qoder",
        Some("q@example.com".into()),
        &json!({
            "data": {
                "totalQuota": { "quotaSummary": { "usedValue": 50.0, "limitValue": 200.0 } },
                "sharedQuota": { "quotaSummary": { "usedValue": 10.0, "limitValue": 50.0 } },
                "orgResourcePackage": { "cap": 100.0, "used": 25.0, "available": true, "expiresAt": "2099-01-01T00:00:00Z" }
            }
        }),
        1_795_000_000_000,
    )
    .unwrap();
    assert_eq!(qoder_summary.windows.len(), 2);
    assert!((qoder_summary.windows[0].used_pct.unwrap() - 24.0).abs() < 1e-6);
    assert!((qoder_summary.windows[1].used_pct.unwrap() - 25.0).abs() < 1e-6);

    let qdb = Connection::open_in_memory().unwrap();
    qdb.execute("CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value BLOB)", []).unwrap();
    qdb.execute(
        "INSERT INTO ItemTable VALUES (?1, ?2)",
        rusqlite::params![
            "secret://aicoding.auth.userInfo",
            br#"{"token":"tok-blob","email":"blob@qoder.com"}"#.as_slice()
        ],
    )
    .unwrap();
    let vrows = qoder_auth::read_vscdb_conn(&qdb).unwrap();
    assert_eq!(vrows.len(), 1);
    assert!(vrows[0].1.contains("tok-blob"));
}
