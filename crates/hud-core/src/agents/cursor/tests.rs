use super::account::{
    build_account_quota, read_sign_in_from_conn, read_sign_in_with_unsealer, CursorSignIn,
    SignInError,
};
use super::periods::{parse_current_period, parse_summary_period, BillingPeriod};
use super::sessions::{read_sessions_from_conn, scan_state_db, scan_turn_logs_dir};
use crate::agents::types::{QuotaStatus, TrackerState, UsageMark};
use crate::protocol::{AgentKind, SessionStatus};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rusqlite::Connection;
use serde_json::json;
use std::fs;
use tempfile::TempDir;

const NOW: i64 = 1_792_993_809_155;

fn make_jwt(sub: &str, exp_secs: i64) -> String {
    let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
    let payload = URL_SAFE_NO_PAD.encode(json!({"sub": sub, "exp": exp_secs}).to_string());
    format!("{header}.{payload}.sig")
}

#[test]
fn cursor_sqlite_reads_composer_headers_and_cursor_disk_kv() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("state.vscdb");
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE composerHeaders(composerId TEXT PRIMARY KEY, value TEXT);
             CREATE TABLE cursorDiskKV(key TEXT PRIMARY KEY, value TEXT);",
        )
        .unwrap();

        let parent = json!({
            "name": "Upgrade auth middleware",
            "createdAt": NOW - 60_000,
            "lastUpdatedAt": NOW - 5_000,
            "conversationCheckpointLastUpdatedAt": NOW - 5_000,
            "workspaceIdentifier": {"uri": {"fsPath": "E:/proj/api"}},
            "modelConfig": {"modelName": "claude-sonnet-4"}
        });
        let child = json!({
            "name": "Run unit tests",
            "createdAt": NOW - 30_000,
            "lastUpdatedAt": NOW - 2_000,
            "subagentInfo": {"parentComposerId": "parent-1"},
            "workspaceIdentifier": {"uri": {"fsPath": "E:/proj/api"}}
        });
        let draft = json!({"name": "Draft", "isDraft": true, "createdAt": NOW});
        let archived = json!({
            "name": "Old archived chat",
            "isArchived": true,
            "createdAt": NOW - 100_000,
            "lastUpdatedAt": NOW - 100_000
        });
        let kv_only = json!({
            "name": "Fallback KV session",
            "createdAt": NOW - 20_000,
            "lastUpdatedAt": NOW - 10_000,
            "workspacePath": "E:/proj/kv"
        });

        conn.execute(
            "INSERT INTO composerHeaders VALUES(?1, ?2)",
            ["parent-1", &parent.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO composerHeaders VALUES(?1, ?2)",
            ["child-1", &child.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO composerHeaders VALUES(?1, ?2)",
            ["draft-1", &draft.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO composerHeaders VALUES(?1, ?2)",
            ["arch-1", &archived.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cursorDiskKV VALUES(?1, ?2)",
            ["composerData:kv-1", &kv_only.to_string()],
        )
        .unwrap();
    }

    let mut tracker = TrackerState::default();
    let first = scan_state_db(&db_path, NOW, &mut tracker);
    assert_eq!(first.sessions.len(), 4);

    let p = first
        .sessions
        .iter()
        .find(|s| s.session_id == "cursor:parent-1")
        .unwrap();
    assert_eq!(p.title_hint.as_deref(), Some("Upgrade auth middleware"));
    assert_eq!(p.cwd.as_deref(), Some("E:/proj/api"));
    assert_eq!(p.model.as_deref(), Some("claude-sonnet-4"));
    assert_eq!(p.status, SessionStatus::Running);

    let c = first
        .sessions
        .iter()
        .find(|s| s.session_id == "cursor:child-1")
        .unwrap();
    assert_eq!(c.parent_session_id.as_deref(), Some("cursor:parent-1"));

    let arch = first
        .sessions
        .iter()
        .find(|s| s.session_id == "cursor:arch-1")
        .unwrap();
    assert_eq!(arch.status, SessionStatus::Idle);

    assert!(first
        .sessions
        .iter()
        .any(|s| s.session_id == "cursor:kv-1" && s.cwd.as_deref() == Some("E:/proj/kv")));

    // Second scan with no DB changes emits nothing
    let second = scan_state_db(&db_path, NOW, &mut tracker);
    assert!(second.sessions.is_empty());

    // Direct conn check still sees all 4
    let conn = Connection::open(&db_path).unwrap();
    assert_eq!(read_sessions_from_conn(&conn, NOW).len(), 4);
}

#[test]
fn cursor_turn_logs_parse_tokens_and_deterministic_event_key() {
    let dir = TempDir::new().unwrap();
    let log = dir.path().join("turns-2026-11.jsonl");
    let lines = [
        json!({
            "session": "cursor:c1",
            "turn": "gen-1",
            "at": NOW,
            "model": "claude-sonnet-4",
            "workspace": "E:/proj/web",
            "usage": {"input": 1200, "output": 350, "read": 5000, "write": 200, "reasoning": 90}
        })
        .to_string(),
        json!({
            "conversation_id": "c2",
            "generation_id": "gen-2",
            "at": NOW + 1000,
            "model_id": "gpt-5",
            "workspace_roots": ["E:/proj/api"],
            "input_tokens": 10_000,
            "output_tokens": 400,
            "cache_read_tokens": 8_000,
            "cache_write_tokens": 100
        })
        .to_string(),
    ];
    fs::write(&log, lines.join("\n") + "\n").unwrap();

    let mut tracker = TrackerState::default();
    let out = scan_turn_logs_dir(dir.path(), &mut tracker);
    assert_eq!(out.usages.len(), 2);
    assert_eq!(out.usages[0].event_key, "cursor:cursor:c1:turn:gen-1");
    assert_eq!(out.usages[0].input_tokens, 1200);
    assert_eq!(out.usages[0].reasoning_tokens, 90);
    assert_eq!(out.usages[0].cache_read_tokens, 5000);

    // Raw hook tokens subtract cache_read from input_tokens
    assert_eq!(out.usages[1].event_key, "cursor:cursor:c2:turn:gen-2");
    assert_eq!(out.usages[1].input_tokens, 2000);
    assert_eq!(out.usages[1].cache_read_tokens, 8000);
    assert_eq!(out.usages[1].model_provider.as_deref(), Some("openai"));

    // One prompt mark per new turn id, using the event timestamp
    assert_eq!(out.marks.len(), 2);
    assert_eq!(out.marks[0].agent, AgentKind::Cursor);
    assert_eq!(out.marks[0].session_id, "cursor:c1");
    assert_eq!(out.marks[0].kind, UsageMark::PROMPT);
    assert_eq!(out.marks[0].at_ms, NOW);
    assert_eq!(out.marks[1].session_id, "cursor:c2");
    assert_eq!(out.marks[1].at_ms, NOW + 1000);

    // Re-scanning unchanged logs emits no duplicate usages or marks
    let dup = scan_turn_logs_dir(dir.path(), &mut tracker);
    assert!(dup.usages.is_empty() && dup.marks.is_empty());
}

#[test]
fn cursor_sign_in_and_billing_periods_build_quota_view() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("CREATE TABLE ItemTable(key TEXT PRIMARY KEY, value TEXT)")
        .unwrap();

    let valid_jwt = make_jwt("auth0|user_abc123", (NOW / 1000) + 3600);
    conn.execute(
        "INSERT INTO ItemTable VALUES('cursorAuth/accessToken', ?1)",
        [&valid_jwt],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ItemTable VALUES('cursorAuth/cachedEmail', 'dev@cursor.sh')",
        [],
    )
    .unwrap();

    let signed = read_sign_in_from_conn(&conn, NOW).unwrap();
    assert_eq!(signed.user, "user_abc123");
    assert_eq!(signed.email.as_deref(), Some("dev@cursor.sh"));

    // Encrypted safe-storage token returns EncryptedToken
    conn.execute(
        "UPDATE ItemTable SET value='cursor-safe-storage:v1:AAAA' WHERE key='cursorAuth/accessToken'",
        [],
    )
    .unwrap();
    assert_eq!(
        read_sign_in_from_conn(&conn, NOW),
        Err(SignInError::EncryptedToken)
    );

    // Expired token returns Expired
    let expired_jwt = make_jwt("auth0|user_abc123", (NOW / 1000) - 10);
    conn.execute(
        "UPDATE ItemTable SET value=?1 WHERE key='cursorAuth/accessToken'",
        [&expired_jwt],
    )
    .unwrap();
    assert_eq!(read_sign_in_from_conn(&conn, NOW), Err(SignInError::Expired));

    // Summary period parsing + AccountQuotaView
    let summary = json!({
        "membershipType": "pro_plus",
        "billingCycleEnd": "2026-12-01T00:00:00Z",
        "individualUsage": {
            "plan": {
                "enabled": true,
                "totalPercentUsed": 35.0,
                "autoPercentUsed": 20.0,
                "apiPercentUsed": 55.0
            },
            "onDemand": {"enabled": true, "used": 1000, "limit": 5000}
        }
    });
    let period = parse_summary_period(&summary);
    let view = build_account_quota(
        &CursorSignIn {
            user: "user_abc123".into(),
            token: "tok".into(),
            email: Some("dev@cursor.sh".into()),
        },
        &summary,
        &period,
        NOW,
    );
    assert_eq!(view.agent, AgentKind::Cursor);
    assert_eq!(view.plan.as_deref(), Some("Pro+"));
    assert_eq!(view.status, QuotaStatus::Ok);
    assert_eq!(view.windows.len(), 4);
    assert_eq!(view.windows[0].label, "Included usage");
    assert_eq!(view.windows[0].used_pct, Some(35.0));
    assert_eq!(view.windows[3].label, "On-demand usage");
    assert_eq!(view.windows[3].used_pct, Some(20.0));

    // Cents-metered GetCurrentPeriodUsage
    let cents_reply = json!({
        "billingCycleEnd": (NOW + 86_400_000).to_string(),
        "planUsage": {"includedSpend": 500, "limit": 2000, "apiSpend": 100, "apiLimit": 400}
    });
    let cents_period = parse_current_period(&cents_reply).unwrap();
    assert_eq!(cents_period.included_pct, Some(25.0));
    assert_eq!(cents_period.third_party_pct, Some(25.0));
}

#[test]
fn cursor_sealed_token_unseals_and_recognizes_merged_plans() {
    use base64::engine::general_purpose::STANDARD;
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("CREATE TABLE ItemTable(key TEXT PRIMARY KEY, value TEXT)")
        .unwrap();

    let valid_jwt = make_jwt("auth0|user_sealed", (NOW / 1000) + 3600);
    let sealed_val = format!("cursor-safe-storage:v1:{}", STANDARD.encode(b"dpapi-blob"));
    conn.execute(
        "INSERT INTO ItemTable VALUES('cursorAuth/accessToken', ?1)",
        [&sealed_val],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ItemTable VALUES('cursorAuth/cachedEmail', 'pro@cursor.sh')",
        [],
    )
    .unwrap();

    let unsealed = read_sign_in_with_unsealer(&conn, NOW, |bytes| {
        assert_eq!(bytes, b"dpapi-blob");
        Ok(valid_jwt.clone())
    })
    .unwrap();
    assert_eq!(unsealed.user, "user_sealed");
    assert_eq!(unsealed.email.as_deref(), Some("pro@cursor.sh"));

    let err = read_sign_in_with_unsealer(&conn, NOW, |_| Err("denied".into()));
    assert_eq!(err, Err(SignInError::EncryptedToken));

    for (raw_plan, expected) in [
        ("premium", "Premium"),
        ("plus", "Plus"),
        ("unified_ultra", "Ultra"),
    ] {
        let view = build_account_quota(
            &unsealed,
            &json!({ "membershipType": raw_plan }),
            &BillingPeriod { included_pct: Some(12.0), ..Default::default() },
            NOW,
        );
        assert_eq!(view.plan.as_deref(), Some(expected));
    }
}

#[test]
fn later_cursor_database_is_used_when_an_earlier_one_fails() {
    use super::select::first_readable;
    use crate::agents::types::AccountQuotaView;
    let failed = AccountQuotaView {
        id: "cursor:old".into(),
        agent: AgentKind::Cursor,
        provider: "Cursor".into(),
        account_label: None,
        plan: None,
        status: QuotaStatus::Error,
        windows: Vec::new(),
        balance: None,
        balance_currency: None,
        note: Some("locked".into()),
        updated_at_ms: NOW,
        reset_credits: None,
    };
    let ok = AccountQuotaView { id: "cursor:new".into(), status: QuotaStatus::Ok, ..failed.clone() };
    let picked = first_readable([failed, ok]).unwrap();
    assert_eq!(picked.id, "cursor:new");
}
