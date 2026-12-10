use super::*;
use crate::test_support::TempDir;

fn invite(store: &Store, room: &str, session: &str, name: &str) -> String {
    store.invite(room, session, name).unwrap();
    store.snapshot(Some(room)).unwrap()["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["session"] == session)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn commander_can_hand_out_two_tasks_and_recover_results_in_order() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("workspace.sqlite");
    let store = Store::initialize(path.clone()).unwrap();
    let room = store.open_project(dir.path(), "Main").unwrap();
    let commander = invite(&store, &room, "chief", "Lead");
    let build = invite(&store, &room, "build", "Builder");
    let review = invite(&store, &room, "review", "Reviewer");
    store.update_policy(&room, Some(&commander), true, 1).unwrap();
    store.assign(&room, &commander, "Fix and review", "parent").unwrap();
    assert!(store.claim().unwrap().is_none());
    store.update_policy(&room, Some(&commander), false, 1).unwrap();
    assert!(store.claim().unwrap().unwrap().commander);
    store.record_delivery("parent", "sent", Some("m-1"), None).unwrap();
    assert!(store
        .delegate("parent", "review", &build, "Unauthorized", "bad")
        .is_err());
    store.delegate("parent", "chief", &build, "Build it", "child1").unwrap();
    store.delegate("parent", "chief", &build, "Build it", "child1").unwrap();
    store
        .delegate("parent", "chief", &review, "Review it", "child2")
        .unwrap();
    assert!(store.report("parent", "chief", "completed", "Too soon").is_err());
    assert_eq!(store.claim().unwrap().unwrap().id, "child1");
    assert!(store.claim().unwrap().is_none());
    store.report("child1", "build", "completed", "Built").unwrap();
    assert_eq!(store.claim().unwrap().unwrap().id, "child2");
    let notice = store.claim_notice().unwrap().unwrap();
    assert_eq!(notice.child, "child1");
    assert_eq!(notice.session, "chief");
    assert_eq!(notice.summary.as_deref(), Some("Built"));
    let restarted = Store::initialize(path).unwrap();
    assert!(restarted.claim_notice().unwrap().is_none());
    restarted
        .report("child2", "review", "needs_input", "Please decide")
        .unwrap();
    assert_eq!(restarted.attention(&std::collections::HashMap::new()).unwrap().len(), 1);
    restarted.report("child2", "review", "completed", "Reviewed").unwrap();
    assert_eq!(restarted.claim_notice().unwrap().unwrap().child, "child2");
    restarted
        .report("parent", "chief", "completed", "Built and reviewed")
        .unwrap();
    let result = restarted.task_for_actor("parent", "chief").unwrap();
    assert_eq!(result["children"].as_array().unwrap().len(), 2);
    assert!(restarted.task_for_actor("parent", "build").is_err());
}

#[test]
fn delegation_refuses_cycles_and_closing_a_parent_cancels_unsent_children() {
    let dir = TempDir::new().unwrap();
    let store = Store::initialize(dir.path().join("workspace.sqlite")).unwrap();
    let room = store.open_project(dir.path(), "Main").unwrap();
    let first = invite(&store, &room, "a", "A");
    let second = invite(&store, &room, "b", "B");
    store.assign(&room, &first, "Root A", "a-root").unwrap();
    store.assign(&room, &second, "Root B", "b-root").unwrap();
    for _ in 0..2 {
        let claimed = store.claim().unwrap().unwrap();
        store.record_delivery(&claimed.id, "sent", None, None).unwrap();
    }
    store.delegate("a-root", "a", &second, "Ask B", "a-child").unwrap();
    assert!(store
        .delegate("b-root", "b", &first, "Ask A", "b-child")
        .unwrap_err()
        .contains("waiting"));
    store.close_task(&room, "a-root").unwrap();
    assert_eq!(
        store.task_for_actor("a-root", "a").unwrap()["children"][0]["status"],
        "cancelled"
    );
}

#[test]
fn persists_two_members_and_only_accepts_results_from_the_assigned_session() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("workspace.sqlite");
    let store = Store::initialize(path.clone()).unwrap();
    let room = store.open_project(dir.path(), "Project chat").unwrap();
    assert_eq!(store.open_project(dir.path(), "Project chat").unwrap(), room);
    store.invite(&room, "codex-a", "Builder").unwrap();
    store.invite(&room, "codex-b", "Reviewer").unwrap();
    let snapshot = store.snapshot(Some(&room)).unwrap();
    let builder = snapshot["members"][0]["id"].as_str().unwrap();
    let reviewer = snapshot["members"][1]["id"].as_str().unwrap();
    store.post(&room, "Background note").unwrap();
    store.assign(&room, builder, "Implement", "request-a").unwrap();
    store.assign(&room, reviewer, "Review", "request-b").unwrap();
    store.assign(&room, reviewer, "Review", "request-b").unwrap();
    assert!(store.assign(&room, builder, "Other body", "request-b").is_err());

    let first = store.claim().unwrap().unwrap();
    let second = store.claim().unwrap().unwrap();
    assert_ne!(first.session, second.session);
    assert!(store
        .report("request-a", "codex-b", "completed", "Wrong author")
        .is_err());
    store.report("request-a", "codex-a", "completed", "Done A").unwrap();
    store.report("request-b", "codex-b", "completed", "Done B").unwrap();
    store
        .record_delivery("request-a", "sent", Some("late-receipt"), None)
        .unwrap();

    let snapshot = Store::initialize(path).unwrap().snapshot(None).unwrap();
    assert_eq!(snapshot["room"], room);
    assert_eq!(snapshot["items"].as_array().unwrap().len(), 3);
    assert!(snapshot["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["result"] == "Done A"));
    assert!(snapshot["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["result"] == "Done B"));
}

#[test]
fn restart_keeps_uncertain_work_from_dispatching_again() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("workspace.sqlite");
    let store = Store::initialize(path.clone()).unwrap();
    let room = store.open_project(dir.path(), "Project chat").unwrap();
    store.invite(&room, "codex-a", "Builder").unwrap();
    let snapshot = store.snapshot(Some(&room)).unwrap();
    let bot = snapshot["members"][0]["id"].as_str().unwrap();
    store.assign(&room, bot, "Task one", "first").unwrap();
    store.assign(&room, bot, "Task two", "second").unwrap();
    assert_eq!(store.claim().unwrap().unwrap().id, "first");
    let restarted = Store::initialize(path).unwrap();
    assert!(restarted.claim().unwrap().is_none());
    restarted
        .report("first", "codex-a", "needs_input", "Need a decision")
        .unwrap();
    assert!(restarted.claim().unwrap().is_none());
    restarted.close_task(&room, "first").unwrap();
    assert_eq!(restarted.claim().unwrap().unwrap().id, "second");
}

#[test]
fn writes_emit_incremental_events_after_commit() {
    use std::sync::{Arc, Mutex};
    let dir = TempDir::new().unwrap();
    let store = Store::initialize(dir.path().join("workspace.sqlite")).unwrap();
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let captured = log.clone();
    let handle = super::super::runtime::Handle::new();
    handle.0.bus.set_sink(Arc::new(move |event| {
        captured.lock().expect("event log").push(serde_json::to_string(event).expect("event json"));
    }));
    assert!(store.1.set(handle.0).is_ok(), "hooks already set");
    let room = store.open_project(dir.path(), "Main").unwrap();
    let cwd = dir.path().to_str().unwrap();
    let chat = store.create_chat(&room, "Ada", cwd, "codex").unwrap();
    store.post(&room, "背景").unwrap();
    store.chat_message(&chat, "stream", "assistant", "你", true).unwrap();
    store.chat_message(&chat, "stream", "assistant", "好", true).unwrap();
    store.chat_state(&chat, "idle", None, None).unwrap();
    let job = store.media_add(&room, "image", "一只猫", "1:1", None, None).unwrap();
    let bot = invite(&store, &room, "codex-a", "Builder");
    store.assign(&room, &bot, "Implement", "request-a").unwrap();
    let claimed = store.claim().unwrap().unwrap();
    store.record_delivery(&claimed.id, "sent", Some("receipt"), None).unwrap();
    store.report(&claimed.id, "codex-a", "completed", "完成了").unwrap();
    let events = log.lock().expect("event log").clone();
    assert!(events.iter().any(|line| line.contains("\"type\":\"room_changed\"")), "{events:?}");
    assert!(events.iter().any(|line| line.contains("\"type\":\"chat_delta\"") && line.contains("你")), "{events:?}");
    assert!(events.iter().any(|line| line.contains("\"type\":\"chat_delta\"") && line.contains("好")), "{events:?}");
    assert!(events.iter().any(|line| line.contains("\"type\":\"chat_state\"") && line.contains("idle")), "{events:?}");
    assert!(events.iter().any(|line| line.contains("\"type\":\"media_updated\"") && line.contains(&job)), "{events:?}");
    assert!(events.iter().any(|line| line.contains("\"type\":\"task_updated\"") && line.contains("完成了")), "{events:?}");
}

#[test]
fn delete_project_clears_every_migrated_child_table() {
    let dir = TempDir::new().unwrap();
    let store = Store::initialize(dir.path().join("workspace.sqlite")).unwrap();
    let room = store.open_project(dir.path(), "Main").unwrap();
    let cwd = dir.path().to_str().unwrap();
    let chat = store.create_chat(&room, "Ada", cwd, "codex").unwrap();
    let bot = invite(&store, &room, "codex-a", "Builder");
    store.assign(&room, &bot, "Implement", "task-1").unwrap();
    let project: String = store.connect().unwrap().query_row("SELECT id FROM project", [], |row| row.get(0)).unwrap();
    let root = store.root(&room).unwrap();
    let db = store.connect().unwrap();
    let now = 1_700_000_000_000_i64;
    db.execute("INSERT INTO chat_queue(id,chat,request,text,created_at) VALUES('q1',?1,'req','later',?2)", [&chat, &now.to_string()]).unwrap();
    db.execute("INSERT INTO chat_checkpoint(id,chat,turn_key,created_at) VALUES('cp1',?1,'turn',?2)", [&chat, &now.to_string()]).unwrap();
    db.execute("INSERT INTO worktree_meta(path,room,created_at) VALUES('wt-1',?1,?2)", [&room, &now.to_string()]).unwrap();
    db.execute("INSERT INTO diff_comment(id,room,worktree_path,file_path,line_num,side,body,created_at) VALUES('dc1',?1,'wt','src/a.rs',1,'right','note',?2)", [&room, &now.to_string()]).unwrap();
    db.execute("INSERT INTO trusted_setup(root,digest,trusted_at) VALUES(?1,'abc',?2)", [&root, &now.to_string()]).unwrap();
    db.execute("INSERT INTO room_note(id,room,key,title,content,author,updated_at) VALUES('n1',?1,'plan','Plan','body','ada',?2)", [&room, &now.to_string()]).unwrap();
    db.execute("INSERT INTO role_preset(id,name,system_prompt) VALUES('custom-role','Custom','Be brief')", ()).unwrap();
    db.execute("INSERT INTO fanout_group(id,room,prompt,created_at) VALUES('fg1',?1,'race',?2)", [&room, &now.to_string()]).unwrap();
    db.execute("INSERT INTO fanout_item(group_id,task_id) VALUES('fg1','task-1')", ()).unwrap();
    db.execute("INSERT INTO workflow_template(id,name,spec_json) VALUES('wtpl','Flow','{}')", ()).unwrap();
    db.execute("INSERT INTO workflow_run(id,room,template_id,status,state_json,created_at) VALUES('wr1',?1,'wtpl','running','{}',?2)", [&room, &now.to_string()]).unwrap();
    db.execute("INSERT INTO workspace_allow_rule(id,scope,project,pattern,created_at) VALUES('ar1','project',?1,'git *',?2)", [&project, &now.to_string()]).unwrap();
    db.execute("INSERT INTO trigger_rule(id,room,kind,name,spec_json,prompt_template) VALUES('tr1',?1,'cron','Nightly','{}','check')", [&room]).unwrap();
    db.execute("INSERT INTO trigger_run(id,rule_id,status,task_id,at) VALUES('trun1','tr1','ok','task-1',?1)", [&now.to_string()]).unwrap();
    db.execute("INSERT INTO im_bridge_config(id,kind,label) VALUES('bridge','slack','Slack')", ()).unwrap();
    db.execute("INSERT INTO memory_proposal(id,project,target_file,title,diff_or_content,created_at) VALUES('mp1',?1,'topics/a.md','A','text',?2)", [&project, &now.to_string()]).unwrap();
    db.execute("INSERT INTO project_skill_pref(project,skill_id,enabled) VALUES(?1,'skill',1)", [&project]).unwrap();
    db.execute("INSERT INTO project_memory_pref(project) VALUES(?1)", [&project]).unwrap();
    db.execute("INSERT INTO remote_host(id,name,ssh_target,auth_mode,status) VALUES('host','Lab','lab','key','offline')", ()).unwrap();
    drop(db);
    store.delete_project(&project).unwrap();
    let db = store.connect().unwrap();
    for table in [
        "project", "room", "task", "managed_chat", "chat_queue", "chat_checkpoint", "worktree_meta", "diff_comment",
        "trusted_setup", "room_note", "fanout_group", "fanout_item", "workflow_run", "workspace_allow_rule",
        "trigger_rule", "trigger_run", "memory_proposal", "project_skill_pref", "project_memory_pref",
    ] {
        let count: i64 = db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0)).unwrap();
        assert_eq!(count, 0, "{table} still has rows");
    }
    let roles: i64 = db.query_row("SELECT COUNT(*) FROM role_preset", [], |row| row.get(0)).unwrap();
    let hosts: i64 = db.query_row("SELECT COUNT(*) FROM remote_host", [], |row| row.get(0)).unwrap();
    let bridges: i64 = db.query_row("SELECT COUNT(*) FROM im_bridge_config", [], |row| row.get(0)).unwrap();
    assert!(roles >= 5, "built-in roles were removed");
    assert_eq!(hosts, 1);
    assert_eq!(bridges, 1);
}
