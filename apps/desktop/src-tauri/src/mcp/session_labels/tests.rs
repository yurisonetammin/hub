use super::*;
use crate::test_support::TempDir;
use serde_json::json;
use std::fs;

#[test]
fn uses_saved_codex_names_and_explicit_project_membership() {
    let home = TempDir::new().unwrap();
    let id = Uuid::new_v4();
    let db = Connection::open(home.path().join("state_5.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE threads (id TEXT PRIMARY KEY, name TEXT, title TEXT, cwd TEXT, project_id TEXT);
        CREATE TABLE projects (id TEXT PRIMARY KEY, name TEXT);
        CREATE TABLE project_roots (project_id TEXT, path TEXT);
        INSERT INTO projects VALUES ('assigned', '自定义项目名'), ('root', '按目录匹配的项目');").unwrap();
    db.execute(
        "INSERT INTO project_roots VALUES ('root', ?1)",
        [r"E:\Workspace"],
    )
    .unwrap();
    db.execute(
        "INSERT INTO threads VALUES (?1, '侧栏对话名', '第一条提示词', ?2, 'assigned')",
        [id.to_string().as_str(), r"\\?\e:\workspace\nested"],
    )
    .unwrap();
    let labels = read_codex(home.path(), &HashSet::from([id]));
    assert_eq!(labels[&id].title.as_deref(), Some("侧栏对话名"));
    assert_eq!(labels[&id].project.as_deref(), Some("自定义项目名"));
    db.execute("UPDATE threads SET project_id = NULL", [])
        .unwrap();
    let labels = read_codex(home.path(), &HashSet::from([id]));
    assert_eq!(labels[&id].project.as_deref(), Some("按目录匹配的项目"));
}

#[test]
fn reads_the_last_valid_index_name_and_legacy_project_state() {
    let home = TempDir::new().unwrap();
    let id = Uuid::new_v4();
    let projectless = Uuid::new_v4();
    let db = Connection::open(home.path().join("state_5.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE threads (id TEXT PRIMARY KEY, title TEXT, cwd TEXT);")
        .unwrap();
    for thread in [id, projectless] {
        db.execute(
            "INSERT INTO threads VALUES (?1, 'Prompt', '/work/subproject')",
            [thread.to_string()],
        )
        .unwrap();
    }
    let old = json!({"id": id.to_string(), "thread_name": "Old name"});
    let new = json!({"id": id.to_string(), "thread_name": "New name"});
    fs::write(
        home.path().join("session_index.jsonl"),
        format!("{old}\n{new}\n{{\n"),
    )
    .unwrap();
    let desktop = json!({
        "local-projects": {"p": {"name": "Legacy project", "rootPaths": ["/work"]}},
        "thread-project-assignments": {(id.to_string()): {"projectKind": "local", "projectId": "p"}},
        "projectless-thread-ids": [projectless.to_string()]
    });
    fs::write(
        home.path().join(".codex-global-state.json"),
        desktop.to_string(),
    )
    .unwrap();
    let labels = read_codex(home.path(), &HashSet::from([id, projectless]));
    assert_eq!(labels[&id].title.as_deref(), Some("New name"));
    assert_eq!(labels[&id].project.as_deref(), Some("Legacy project"));
    assert!(labels[&projectless].projectless);
    assert_eq!(labels[&projectless].project, None);
}

#[test]
fn matches_complete_path_components_and_uses_the_deepest_root() {
    let roots = [
        ("wrong", r"E:\Work\Sub"),
        ("top", r"E:\Work"),
        ("right", r"e:\work\Sub Other"),
    ];
    assert_eq!(
        best_project(r"\\?\E:\Work\Sub Other\Child", roots.into_iter()).as_deref(),
        Some("right")
    );
    assert!(!path_matches(r"E:\Work\Subdivision", r"E:\Work\Sub"));
    assert_eq!(folder_name(r"E:\Work\Sub Other\"), Some("Sub Other"));
    assert_eq!(folder_name("/work/subproject/"), Some("subproject"));
    assert_eq!(folder_name("E:/"), None);
}
