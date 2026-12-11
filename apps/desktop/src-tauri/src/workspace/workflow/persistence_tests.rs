use serde_json::json;

use super::runs;
use crate::{
    test_support::TempDir,
    workspace::{managed::Service, Store},
};

#[test]
fn restart_keeps_the_gate_and_dispatches_the_successor_once() {
    let dir = TempDir::new().unwrap();
    let database = dir.path().join("workspace.sqlite");
    let store = Store::initialize(database.clone()).unwrap();
    let room = store.open_project(dir.path(), "Main").unwrap();
    store.invite(&room, "test-session", "Developer").unwrap();
    let snapshot = store.snapshot(Some(&room)).unwrap();
    let bot = snapshot["members"][0]["id"].as_str().unwrap();
    let spec = json!({"nodes":[
        {"id":"plan","bot":bot,"prompt":"Draft a plan"},
        {"id":"review","type":"human_gate","needs":["plan"]},
        {"id":"implement","bot":bot,"needs":["review"],"prompt":"Apply: {{prev.summary}}"}
    ]});
    let template = runs::save(&store, "Delivery", &spec).unwrap();
    let run = runs::create(&store, &room, template["id"].as_str().unwrap()).unwrap();
    let run = run["id"].as_str().unwrap();
    runs::tick(&store).unwrap();
    let plan = store.claim().unwrap().unwrap();
    assert!(store.claim().unwrap().is_none());
    store
        .report(&plan.id, "test-session", "completed", "Plan ready.")
        .unwrap();
    runs::tick(&store).unwrap();
    let inbox = store.inbox_extra().unwrap();
    assert!(inbox
        .iter()
        .any(|entry| entry["id"] == run && entry["gate"] == "review"));
    let store = Store::initialize(database).unwrap();
    assert!(store.claim().unwrap().is_none());
    runs::resolve(
        &store,
        &Service::default(),
        &room,
        run,
        "review",
        true,
        "Use the existing parser.",
    )
    .unwrap();
    runs::tick(&store).unwrap();
    runs::tick(&store).unwrap();
    let next = store.claim().unwrap().unwrap();
    assert_eq!(next.prompt, "Apply: Use the existing parser.");
    store
        .report(&next.id, "test-session", "completed", "Done.")
        .unwrap();
    runs::tick(&store).unwrap();
    assert!(store.claim().unwrap().is_none());
    assert_eq!(
        runs::list(&store, &room).unwrap()["runs"][0]["status"],
        "completed"
    );
}
