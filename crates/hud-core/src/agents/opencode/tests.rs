use super::account::parse_opencode_go_usage;
use super::legacy::scan_legacy_dir;
use super::observer::{observer_script, scan_turn_dir};
use super::sqlite::read_from_conn;
use super::{KILO_STORE, MIMO_CODE_STORE, OPENCODE_STORE, TELEAGENT_STORE};
use crate::agents::types::{QuotaStatus, TrackerState};
use crate::protocol::{AgentKind, SessionStatus};
use rusqlite::Connection;
use serde_json::json;
use std::fs;
use tempfile::TempDir;

const NOW: i64 = 1_792_470_060_000;

fn mem_db(sql: &str) -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(sql).unwrap();
    conn
}

#[test]
fn opencode_sqlite_reads_v1_messages_parts_and_local_free_provider() {
    let db = mem_db(
        "CREATE TABLE session(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_archived INTEGER,parent_id TEXT);
         CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,data TEXT);
         CREATE TABLE part(id TEXT PRIMARY KEY,session_id TEXT,message_id TEXT,data TEXT);
         INSERT INTO session VALUES('ses_1','New session - 2026-10-20T10:00:00.000Z','/repo/app',NULL,NULL);
         INSERT INTO part VALUES('p1','ses_1','m1','{\"type\":\"tool\",\"tool\":\"bash\",\"state\":{\"status\":\"running\"}}');",
    );
    db.execute(
        "INSERT INTO message VALUES('m1','ses_1',?1)",
        [json!({
            "role": "assistant",
            "time": {"created": NOW - 10_000, "completed": NOW - 5_000},
            "modelID": "qwen2.5-coder",
            "providerID": "ollama",
            "finish": "stop",
            "tokens": {"input": 500, "output": 120, "reasoning": 30, "cache": {"read": 200, "write": 50}}
        })
        .to_string()],
    )
    .unwrap();

    let out = read_from_conn(&db, &OPENCODE_STORE, NOW).unwrap();
    assert_eq!(out.usages.len(), 1);
    assert_eq!(out.usages[0].event_key, "opencode:opencode:ses_1:m1");
    assert_eq!(out.usages[0].input_tokens, 500);
    assert_eq!(out.usages[0].output_tokens, 120);
    assert_eq!(out.usages[0].reasoning_tokens, 30);
    assert_eq!(out.usages[0].cache_read_tokens, 200);
    assert_eq!(out.usages[0].cache_write_tokens, 50);
    assert!(out.usages[0].is_local_free);
    assert_eq!(out.usages[0].duration_ms, Some(5_000));

    assert_eq!(out.sessions.len(), 1);
    assert_eq!(out.sessions[0].title_hint, None); // synthetic title filtered
    assert_eq!(out.sessions[0].active_tools, vec!["bash".to_string()]);
    assert_eq!(out.sessions[0].status, SessionStatus::Running);
}

#[test]
fn kilo_skips_migrated_tasks_and_broken_json_rows() {
    let db = mem_db(
        "CREATE TABLE session(id TEXT PRIMARY KEY,parent_id TEXT,directory TEXT,title TEXT,time_archived INTEGER);
         CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,data TEXT);
         INSERT INTO session VALUES('ses_1',NULL,'/work/app','Fix login',NULL);
         INSERT INTO session VALUES('ses_2','ses_1','/work/app','Child session - 2026-10-20T10:00:00.000Z',NULL);
         INSERT INTO session VALUES('ses_migrated_abc',NULL,'/work/old','Old',NULL);
         INSERT INTO message VALUES('msg_2','ses_1','{\"role\":\"assistant\",\"time\":{\"created\":1792470001000,\"completed\":1792470030000},\"modelID\":\"claude-sonnet-4\",\"providerID\":\"kilo\",\"tokens\":{\"input\":1000,\"output\":200,\"reasoning\":40,\"cache\":{\"read\":500,\"write\":100}},\"finish\":\"stop\"}');
         INSERT INTO message VALUES('msg_3','ses_1','{\"role\":\"assistant\",\"time\":{\"created\":1792470040000,\"completed\":1792470060000},\"modelID\":\"claude-sonnet-4\",\"providerID\":\"kilo\",\"tokens\":{\"input\":300,\"output\":40},\"finish\":\"tool-calls\"}');
         INSERT INTO message VALUES('msg_4','ses_2','{\"role\":\"assistant\",\"time\":{\"created\":1792470010000,\"completed\":1792470020000},\"modelID\":\"gpt-5\",\"providerID\":\"openai\",\"tokens\":{\"input\":50,\"output\":5},\"finish\":\"stop\"}');
         INSERT INTO message VALUES('msg_mig','ses_migrated_abc','{\"role\":\"assistant\",\"time\":{\"created\":1790000000000},\"tokens\":{\"input\":10,\"output\":2}}');
         INSERT INTO message VALUES('msg_bad','ses_1','{\"role\":\"assistant\",');",
    );

    let out = read_from_conn(&db, &KILO_STORE, NOW).unwrap();
    let keys: Vec<_> = out.usages.iter().map(|u| u.event_key.as_str()).collect();
    assert_eq!(
        keys,
        ["kilo:kilo:ses_1:msg_2", "kilo:kilo:ses_1:msg_3", "kilo:kilo:ses_2:msg_4"]
    );
    assert_eq!(out.usages[0].duration_ms, Some(29_000));
    assert_eq!(out.usages[1].duration_ms, None); // tool-calls excluded
    let child = out.sessions.iter().find(|s| s.session_id == "kilo:ses_2").unwrap();
    assert_eq!(child.parent_session_id.as_deref(), Some("kilo:ses_1"));
}

#[test]
fn mimo_code_excludes_external_imports_and_fallback_titles() {
    let db = mem_db(
        "CREATE TABLE session(id TEXT PRIMARY KEY,parent_id TEXT,directory TEXT,title TEXT,title_source TEXT,time_archived INTEGER);
         CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,data TEXT);
         CREATE TABLE external_import(source TEXT,session_id TEXT,message_ids TEXT);
         INSERT INTO session VALUES('ses_own',NULL,'/work','Untitled','fallback',NULL);
         INSERT INTO session VALUES('ses_cc',NULL,'/work','Imported','user',NULL);
         INSERT INTO session VALUES('ses_old',NULL,'/work','Legacy import','user',NULL);
         INSERT INTO message VALUES('msg_own','ses_own','{\"role\":\"assistant\",\"time\":{\"created\":1792470001000},\"modelID\":\"mimo-v2-pro\",\"providerID\":\"xiaomi\",\"tokens\":{\"input\":800,\"output\":120,\"reasoning\":30}}');
         INSERT INTO message VALUES('msg_cc_1','ses_cc','{\"role\":\"assistant\",\"time\":{\"created\":1792400001000},\"modelID\":\"claude-opus-4\",\"providerID\":\"anthropic\",\"tokens\":{\"input\":9000,\"output\":900}}');
         INSERT INTO message VALUES('msg_cc_2','ses_cc','{\"role\":\"assistant\",\"time\":{\"created\":1792470100000},\"modelID\":\"mimo-v2-pro\",\"providerID\":\"xiaomi\",\"tokens\":{\"input\":60,\"output\":6}}');
         INSERT INTO message VALUES('msg_old','ses_old','{\"role\":\"assistant\",\"time\":{\"created\":1792300001000},\"tokens\":{\"input\":7000,\"output\":700}}');
         INSERT INTO external_import VALUES('cc','ses_cc','[\"msg_cc_1\"]');
         INSERT INTO external_import VALUES('cc','ses_old',NULL);",
    );

    let out = read_from_conn(&db, &MIMO_CODE_STORE, NOW).unwrap();
    let keys: Vec<_> = out.usages.iter().map(|u| u.event_key.as_str()).collect();
    assert_eq!(
        keys,
        ["mimo_code:mimocode:ses_own:msg_own", "mimo_code:mimocode:ses_cc:msg_cc_2"]
    );
    let own = out.sessions.iter().find(|s| s.session_id == "mimocode:ses_own").unwrap();
    assert_eq!(own.title_hint, None);
}

#[test]
fn teleagent_and_legacy_json_and_observer_and_go_quota_work() {
    let db = mem_db(
        "CREATE TABLE session(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_archived INTEGER,parent_id TEXT);
         CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,data TEXT);
         INSERT INTO session VALUES('ses_t','调研报告','/work/report',NULL,NULL);
         INSERT INTO message VALUES('msg_t','ses_t','{\"role\":\"assistant\",\"finish\":\"stop\",\"time\":{\"created\":1794389084772,\"completed\":1794389090000},\"modelID\":\"chat-pro\",\"providerID\":\"NewApi\",\"tokens\":{\"input\":12,\"output\":3,\"reasoning\":1,\"cache\":{\"read\":4,\"write\":2}}}');",
    );
    let ta = read_from_conn(&db, &TELEAGENT_STORE, 1_794_389_095_000).unwrap();
    assert_eq!(ta.usages.len(), 1);
    assert_eq!(ta.usages[0].agent, AgentKind::TeleAgent);
    assert_eq!(ta.usages[0].cache_write_tokens, 2);
    assert_eq!(ta.sessions[0].title_hint.as_deref(), Some("调研报告"));

    // Legacy JSON storage
    let dir = TempDir::new().unwrap();
    let msg_dir = dir.path().join("storage").join("message").join("ses_leg");
    let sess_dir = dir.path().join("storage").join("session").join("global");
    fs::create_dir_all(&msg_dir).unwrap();
    fs::create_dir_all(&sess_dir).unwrap();
    fs::write(
        sess_dir.join("ses_leg.json"),
        json!({"id": "ses_leg", "title": "Legacy task", "directory": "/legacy/proj"}).to_string(),
    )
    .unwrap();
    fs::write(
        msg_dir.join("msg_1.json"),
        json!({
            "id": "msg_1",
            "sessionID": "ses_leg",
            "role": "assistant",
            "time": {"created": NOW - 5000, "completed": NOW},
            "modelID": "deepseek-v3",
            "providerID": "deepseek",
            "finish": "stop",
            "tokens": {"input": 300, "output": 80, "reasoning": 20, "cache": {"read": 100, "write": 0}}
        })
        .to_string(),
    )
    .unwrap();

    let mut tracker = TrackerState::default();
    let leg = scan_legacy_dir(dir.path(), &mut tracker);
    assert_eq!(leg.usages.len(), 1);
    assert_eq!(leg.usages[0].event_key, "opencode:opencode:ses_leg:msg_1");
    assert_eq!(leg.sessions[0].title_hint.as_deref(), Some("Legacy task"));

    // Observer v1/v2 script & turn record reader
    let oc_script = observer_script(AgentKind::OpenCode).unwrap();
    assert!(oc_script.contains("@opencode/plugin"));
    assert!(oc_script.contains("function setup(ctx)"));
    assert!(observer_script(AgentKind::Kilo).unwrap().contains("export const AgentHUDSessionObserver = server;"));
    assert!(observer_script(AgentKind::TeleAgent).is_none());

    let turns_dir = dir.path().join("agent-hud").join("turns");
    fs::create_dir_all(&turns_dir).unwrap();
    fs::write(
        turns_dir.join("turn1.json"),
        json!({
            "version": 1,
            "sessionID": "opencode:ses_obs",
            "workspace": "/repo",
            "title": "Observer turn",
            "model": "claude-sonnet-4",
            "turnID": "t1",
            "startedAtMs": NOW - 3000,
            "completedAtMs": NOW
        })
        .to_string(),
    )
    .unwrap();
    let obs = scan_turn_dir(&turns_dir, AgentKind::OpenCode, &mut tracker);
    assert_eq!(obs.sessions.len(), 1);
    assert_eq!(obs.sessions[0].last_duration_ms, Some(3000));

    // OpenCode Go coding plan quota parsing
    let go_json = json!({
        "usage": {
            "rolling": {"percent": 22.5, "resetsAt": "2026-11-26T18:00:00Z"},
            "weekly": {"percent": 40.0, "resetsAt": "2026-12-01T00:00:00Z"},
            "monthly": {"percent": 15.0}
        }
    });
    let quota = parse_opencode_go_usage(&go_json, "fp1234", NOW).unwrap();
    assert_eq!(quota.status, QuotaStatus::Ok);
    assert_eq!(quota.windows.len(), 3);
    assert_eq!(quota.windows[0].label, "5-hour limit");
    assert_eq!(quota.windows[0].used_pct, Some(22.5));
}
