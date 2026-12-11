//! Named, idempotent schema steps. Branches can merge in any order because
//! each step is keyed by name instead of a single user_version integer.

use rusqlite::{params, Connection};

const STEPS: &[(&str, fn(&Connection) -> Result<(), String>)] = &[
    ("d1_runtime_v1", d1),
    ("d2_multi_harness_v1", d2),
    ("d3_delivery_loop_v1", d3),
    ("d4_rich_chat_v1", d4),
    ("d5_orchestration_v1", d5),
    ("d6_governance_automation_v1", d6),
    ("d7_memory_skills_v1", d7),
    ("d8_hud_synergy_v1", d8),
    ("d9_remote_v1", d9),
    ("d10_media_pipeline_v1", d10),
    ("wave4_gateway_v1", gateway),
    ("wave3_fanout_v1", fanout),
    ("wave3_trigger_v1", |db| add_column(db, "task", "read_only", "INTEGER NOT NULL DEFAULT 0")),
];

pub(super) fn apply(db: &Connection) -> Result<(), String> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS schema_migrations(name TEXT PRIMARY KEY, applied_at INTEGER NOT NULL);")
        .map_err(super::error)?;
    for (name, step) in STEPS {
        let done: bool = db
            .query_row("SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE name=?1)", [name], |row| row.get(0))
            .map_err(super::error)?;
        if done {
            continue;
        }
        step(db)?;
        db.execute("INSERT INTO schema_migrations(name, applied_at) VALUES(?1,?2)", params![name, super::time()])
            .map_err(super::error)?;
    }
    Ok(())
}

fn column(db: &Connection, table: &str, name: &str) -> Result<bool, String> {
    let sql = format!("SELECT EXISTS(SELECT 1 FROM pragma_table_info('{table}') WHERE name=?1)");
    db.query_row(&sql, [name], |row| row.get(0)).map_err(super::error)
}

fn add_column(db: &Connection, table: &str, name: &str, decl: &str) -> Result<(), String> {
    if column(db, table, name)? {
        return Ok(());
    }
    db.execute(&format!("ALTER TABLE {table} ADD COLUMN {name} {decl}"), []).map_err(super::error)?;
    Ok(())
}

fn d1(db: &Connection) -> Result<(), String> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS chat_queue(
        id TEXT PRIMARY KEY, chat TEXT NOT NULL REFERENCES managed_chat(id), request TEXT NOT NULL,
        text TEXT NOT NULL, mode TEXT NOT NULL DEFAULT 'queue', created_at INTEGER NOT NULL, UNIQUE(chat, request));")
        .map_err(super::error)
}

fn d2(db: &Connection) -> Result<(), String> {
    add_column(db, "bot", "client", "TEXT NOT NULL DEFAULT 'codex'")?;
    add_column(db, "managed_chat", "model", "TEXT")?;
    add_column(db, "managed_chat", "reasoning_effort", "TEXT")?;
    add_column(db, "managed_chat", "sandbox_mode", "TEXT NOT NULL DEFAULT 'workspace-write'")?;
    add_column(db, "managed_chat", "approval_policy", "TEXT NOT NULL DEFAULT 'on-request'")?;
    add_column(db, "managed_chat", "system_prompt", "TEXT")?;
    add_column(db, "managed_chat", "handoff_from", "TEXT")?;
    Ok(())
}

fn d3(db: &Connection) -> Result<(), String> {
    db.execute_batch("
        CREATE TABLE IF NOT EXISTS worktree_meta(path TEXT PRIMARY KEY, room TEXT NOT NULL, branch TEXT, base_ref TEXT, setup_status TEXT, created_at INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS chat_checkpoint(id TEXT PRIMARY KEY, chat TEXT NOT NULL REFERENCES managed_chat(id), message_seq INTEGER, turn_key TEXT NOT NULL, before_ref TEXT, after_ref TEXT, files_changed INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS diff_comment(id TEXT PRIMARY KEY, room TEXT NOT NULL, worktree_path TEXT NOT NULL, file_path TEXT NOT NULL, line_num INTEGER NOT NULL, side TEXT NOT NULL, body TEXT NOT NULL, resolved INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS trusted_setup(root TEXT PRIMARY KEY, digest TEXT NOT NULL, trusted_at INTEGER NOT NULL);
    ").map_err(super::error)
}

fn d4(db: &Connection) -> Result<(), String> {
    add_column(db, "chat_message", "kind", "TEXT NOT NULL DEFAULT 'text'")?;
    add_column(db, "chat_message", "meta_json", "TEXT")
}

fn d5(db: &Connection) -> Result<(), String> {
    db.execute_batch("
        CREATE TABLE IF NOT EXISTS room_note(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES room(id), key TEXT NOT NULL, title TEXT NOT NULL, content TEXT NOT NULL, author TEXT NOT NULL, updated_at INTEGER NOT NULL, UNIQUE(room, key));
        CREATE TABLE IF NOT EXISTS role_preset(id TEXT PRIMARY KEY, name TEXT NOT NULL, engine_hint TEXT, system_prompt TEXT NOT NULL, sandbox_mode TEXT, allowed_tools_json TEXT, builtin INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS fanout_group(id TEXT PRIMARY KEY, room TEXT NOT NULL, prompt TEXT NOT NULL, winner_task TEXT, created_at INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS fanout_item(group_id TEXT NOT NULL REFERENCES fanout_group(id), task_id TEXT NOT NULL REFERENCES task(id), worktree_path TEXT, PRIMARY KEY(group_id, task_id));
        CREATE TABLE IF NOT EXISTS workflow_template(id TEXT PRIMARY KEY, name TEXT NOT NULL, spec_json TEXT NOT NULL, builtin INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS workflow_run(id TEXT PRIMARY KEY, room TEXT NOT NULL, template_id TEXT NOT NULL, status TEXT NOT NULL, state_json TEXT NOT NULL, created_at INTEGER NOT NULL);
    ").map_err(super::error)?;
    add_column(db, "bot", "role_id", "TEXT")?;
    add_column(db, "bot", "archived", "INTEGER NOT NULL DEFAULT 0")?;
    widen_policy(db)?;
    for (id, name, prompt) in ROLES {
        db.execute("INSERT OR IGNORE INTO role_preset(id,name,system_prompt,builtin) VALUES(?1,?2,?3,1)", params![id, name, prompt])
            .map_err(super::error)?;
    }
    Ok(())
}

fn fanout(db: &Connection) -> Result<(), String> {
    add_column(db, "fanout_group", "base_ref", "TEXT")?;
    add_column(db, "fanout_group", "target_branch", "TEXT")?;
    add_column(db, "fanout_item", "branch", "TEXT")
}

fn d6(db: &Connection) -> Result<(), String> {
    db.execute_batch("
        CREATE TABLE IF NOT EXISTS workspace_allow_rule(id TEXT PRIMARY KEY, scope TEXT NOT NULL, project TEXT, chat TEXT, pattern TEXT NOT NULL, action TEXT NOT NULL DEFAULT 'allow', created_at INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS trigger_rule(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES room(id), kind TEXT NOT NULL, name TEXT NOT NULL, spec_json TEXT NOT NULL, target_bot TEXT, prompt_template TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, last_run_at INTEGER, next_run_at INTEGER, cooldown_secs INTEGER NOT NULL DEFAULT 60, day_count INTEGER NOT NULL DEFAULT 0, day_key TEXT);
        CREATE TABLE IF NOT EXISTS trigger_run(id TEXT PRIMARY KEY, rule_id TEXT NOT NULL REFERENCES trigger_rule(id), status TEXT NOT NULL, task_id TEXT, detail TEXT, at INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS im_bridge_config(id TEXT PRIMARY KEY, kind TEXT NOT NULL, label TEXT NOT NULL, events_json TEXT NOT NULL DEFAULT '[]', enabled INTEGER NOT NULL DEFAULT 0);
    ").map_err(super::error)
}

fn d7(db: &Connection) -> Result<(), String> {
    db.execute_batch("
        CREATE TABLE IF NOT EXISTS memory_proposal(id TEXT PRIMARY KEY, project TEXT NOT NULL, target_file TEXT NOT NULL, title TEXT NOT NULL, diff_or_content TEXT NOT NULL, author_bot TEXT, status TEXT NOT NULL DEFAULT 'pending', created_at INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS project_skill_pref(project TEXT NOT NULL, skill_id TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, PRIMARY KEY(project, skill_id));
        CREATE TABLE IF NOT EXISTS project_memory_pref(project TEXT PRIMARY KEY, shared INTEGER NOT NULL DEFAULT 1, auto_inject INTEGER NOT NULL DEFAULT 1);
    ").map_err(super::error)
}

fn d8(db: &Connection) -> Result<(), String> {
    add_column(db, "room_policy", "daily_budget_usd", "REAL")?;
    add_column(db, "room_policy", "task_budget_usd", "REAL")?;
    add_column(db, "task", "tokens_in", "INTEGER")?;
    add_column(db, "task", "tokens_out", "INTEGER")?;
    add_column(db, "task", "tokens_cache", "INTEGER")?;
    add_column(db, "task", "cost_usd", "REAL")
}

fn d9(db: &Connection) -> Result<(), String> {
    add_column(db, "project", "host_id", "TEXT NOT NULL DEFAULT 'local'")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS remote_host(id TEXT PRIMARY KEY, name TEXT NOT NULL, ssh_target TEXT NOT NULL, port INTEGER NOT NULL DEFAULT 22, auth_mode TEXT NOT NULL, status TEXT NOT NULL, last_seen_at INTEGER);")
        .map_err(super::error)
}

fn gateway(db: &Connection) -> Result<(), String> {
    add_column(db, "project", "remote_path", "TEXT")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS remote_pairing(singleton INTEGER PRIMARY KEY CHECK(singleton=1), devices_json TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS remote_relay(singleton INTEGER PRIMARY KEY CHECK(singleton=1), endpoint TEXT NOT NULL);")
        .map_err(super::error)
}

fn d10(db: &Connection) -> Result<(), String> {
    add_column(db, "media_job", "provider", "TEXT NOT NULL DEFAULT 'gemini'")?;
    add_column(db, "media_job", "model", "TEXT")?;
    add_column(db, "media_job", "params_json", "TEXT")?;
    add_column(db, "media_job", "source_path", "TEXT")?;
    add_column(db, "media_job", "batch_id", "TEXT")?;
    add_column(db, "media_job", "exported_path", "TEXT")
}

fn widen_policy(db: &Connection) -> Result<(), String> {
    let sql: String = db.query_row("SELECT sql FROM sqlite_master WHERE name='room_policy'", [], |row| row.get(0)).map_err(super::error)?;
    if sql.contains("BETWEEN 1 AND 16") && column(db, "room_policy", "commander_prompt")? && column(db, "room_policy", "daily_budget_usd")? {
        return Ok(());
    }
    db.pragma_update(None, "foreign_keys", false).map_err(super::error)?;
    db.execute_batch("DROP TABLE IF EXISTS room_policy_next;
        CREATE TABLE room_policy_next(room TEXT PRIMARY KEY REFERENCES room(id), commander TEXT REFERENCES bot(id),
            paused INTEGER NOT NULL DEFAULT 0, parallel INTEGER NOT NULL DEFAULT 2 CHECK(parallel BETWEEN 1 AND 16),
            commander_prompt TEXT, daily_budget_usd REAL, task_budget_usd REAL);")
        .map_err(super::error)?;
    let known = ["commander", "paused", "parallel", "commander_prompt", "daily_budget_usd", "task_budget_usd"];
    let mut names = vec!["room".to_owned()];
    for name in known {
        if column(db, "room_policy", name)? {
            names.push(name.to_owned());
        }
    }
    let list = names.join(",");
    db.execute(&format!("INSERT INTO room_policy_next({list}) SELECT {list} FROM room_policy"), []).map_err(super::error)?;
    db.execute_batch("DROP TABLE room_policy; ALTER TABLE room_policy_next RENAME TO room_policy;").map_err(super::error)?;
    db.pragma_update(None, "foreign_keys", true).map_err(super::error)?;
    Ok(())
}

const ROLES: &[(&str, &str, &str)] = &[
    ("architect", "Architect", "You are the architect. Produce a short plan, constraints, and the files to touch."),
    ("coder", "Coder", "You are the coder. Implement the agreed plan and keep the diff small."),
    ("reviewer", "Reviewer", "You are the reviewer. Look for bugs, missing tests, and risky commands."),
    ("qa", "QA Tester", "You are QA. Run the project's tests and report failures with the command you ran."),
    ("media", "Media Designer", "You are the media designer. Propose images or video with workspace_draft_media."),
];
