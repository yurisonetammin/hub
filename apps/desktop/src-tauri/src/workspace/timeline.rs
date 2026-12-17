use serde_json::{json, Value};
use std::collections::BTreeSet;

use super::{memory::truncate_utf8, store::{error, Store}};

struct TaskRow {
    id: String,
    room: String,
    session: String,
    actor: String,
    prompt: String,
    status: String,
    result: Option<String>,
    detail: Option<String>,
    at: i64,
    engine: Option<String>,
    parent_id: Option<String>,
    parent_actor: Option<String>,
    parent_engine: Option<String>,
    parent_at: Option<i64>,
    chat_id: Option<String>,
}

pub(super) fn build(store: &Store, room: Option<&str>, chat: Option<&str>) -> Result<Value, String> {
    let db = store.connect()?;
    let room_id: Option<String> = match room.filter(|value| !value.is_empty()) {
        Some(value) => Some(value.to_owned()),
        None => db.query_row("SELECT room FROM last_room WHERE singleton=1", [], |r| r.get(0)).ok(),
    };
    let tasks = query_tasks(&db, room_id.as_deref())?;
    let mut events = Vec::new();
    let mut seen_lanes = BTreeSet::new();
    let mut lanes = Vec::new();
    let mut push_lane = |id: &str, label: &str, engine: Option<&str>| {
        if seen_lanes.insert(id.to_owned()) {
            lanes.push(json!({ "id": id, "label": label, "engine": engine }));
        }
    };

    // Fetch the newest page, then keep insertion order for tasks with the same timestamp.
    for row in tasks.iter().rev() {
        let actor_lane = row.chat_id.as_deref().unwrap_or(&row.session).to_owned();
        let actor_engine = row.engine.as_deref().or_else(|| infer_engine(&row.session));
        push_lane(&actor_lane, &row.actor, actor_engine);

        if let (Some(_parent), Some(parent_actor)) = (&row.parent_id, &row.parent_actor) {
            let from_lane = format!("parent:{parent_actor}");
            push_lane(&from_lane, parent_actor, row.parent_engine.as_deref());
            events.push(json!({
                "id": format!("sub:{}", row.id),
                "at": row.at,
                "kind": "subagent",
                "fromLane": from_lane,
                "toLane": actor_lane,
                "actor": row.actor,
                "fromActor": parent_actor,
                "engine": actor_engine,
                "summary": truncate_utf8(&row.prompt, 140),
                "status": row.status,
                "durationMs": row.parent_at.map(|p| (row.at - p).max(0)),
                "taskId": row.id,
                "chatId": row.chat_id,
                "room": row.room,
                "isRelay": true,
                "isError": row.status == "failed" || row.status == "uncertain",
            }));
        } else {
            push_lane("user", "You", Some("user"));
            events.push(json!({
                "id": format!("task:{}", row.id),
                "at": row.at,
                "kind": "dispatch",
                "fromLane": "user",
                "toLane": actor_lane,
                "actor": row.actor,
                "fromActor": "You",
                "engine": actor_engine,
                "summary": truncate_utf8(&row.prompt, 140),
                "status": row.status,
                "durationMs": Option::<i64>::None,
                "taskId": row.id,
                "chatId": row.chat_id,
                "room": row.room,
                "isRelay": false,
                "isError": row.status == "failed" || row.status == "uncertain",
            }));
        }

        if matches!(row.status.as_str(), "completed" | "failed" | "cancelled") {
            let is_err = row.status == "failed";
            let is_relay = row.parent_actor.is_some();
            let to_lane = row.parent_actor.as_ref().map(|p| format!("parent:{p}")).unwrap_or_else(|| "user".into());
            let body = row.result.as_deref().or(row.detail.as_deref()).unwrap_or(&row.prompt);
            events.push(json!({
                "id": format!("res:{}", row.id),
                "at": row.at.saturating_add(1),
                "kind": if is_err { "error" } else { "reply" },
                "fromLane": actor_lane,
                "toLane": to_lane,
                "actor": row.actor,
                "fromActor": row.actor,
                "engine": actor_engine,
                "summary": truncate_utf8(body, 140),
                "status": row.status,
                "durationMs": row.parent_at.map(|p| (row.at - p).max(0)),
                "taskId": row.id,
                "chatId": row.chat_id,
                "room": row.room,
                "isRelay": is_relay,
                "isError": is_err,
            }));
        }
    }

    append_chat_events(&db, room_id.as_deref(), chat, &mut events, &mut push_lane)?;
    events.sort_by_key(|ev| ev["at"].as_i64().unwrap_or(0));

    let relay = events.iter().filter(|ev| ev["isRelay"] == true).count();
    let errs = events.iter().filter(|ev| ev["isError"] == true).count();
    Ok(json!({
        "room": room_id,
        "lanes": lanes,
        "events": events,
        "counts": { "all": events.len(), "relay": relay, "error": errs }
    }))
}

fn append_chat_events(
    db: &rusqlite::Connection,
    room: Option<&str>,
    chat: Option<&str>,
    events: &mut Vec<Value>,
    push_lane: &mut impl FnMut(&str, &str, Option<&str>),
) -> Result<(), String> {
    let mut stmt = db.prepare(
        "SELECT id, room, name, engine, status, detail FROM managed_chat
         WHERE (?1 IS NULL OR room=?1) AND status IN ('running','approval','failed')",
    ).map_err(error)?;
    let active: Vec<(String, String, String, String, String, Option<String>)> = stmt
        .query_map([room], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
        .map_err(error)?
        .collect::<rusqlite::Result<_>>()
        .map_err(error)?;
    for (cid, rid, name, engine, status, detail) in active {
        push_lane(&cid, &name, Some(&engine));
        if status == "approval" || status == "failed" {
            let at = chrono::Utc::now().timestamp_millis();
            events.push(json!({
                "id": format!("chat:{cid}:{status}"),
                "at": at,
                "kind": if status == "approval" { "approval" } else { "error" },
                "fromLane": cid,
                "toLane": cid,
                "actor": name,
                "engine": engine,
                "summary": detail.as_deref().unwrap_or(&status),
                "status": status,
                "taskId": Value::Null,
                "chatId": cid,
                "room": rid,
                "isRelay": false,
                "isError": status == "failed",
            }));
        }
    }
    if let Some(cid) = chat.filter(|v| !v.is_empty()) {
        if let Ok((name, engine, rid)) = db.query_row(
            "SELECT name, engine, room FROM managed_chat WHERE id=?1",
            [cid],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
        ) {
            push_lane(cid, &name, Some(&engine));
            if events.is_empty() {
                push_lane("user", "You", Some("user"));
                let mut mstmt = db.prepare(
                    "SELECT seq, role, text FROM (SELECT seq, role, text FROM chat_message WHERE chat=?1 AND role IN ('user','assistant') ORDER BY seq DESC LIMIT 12) ORDER BY seq",
                ).map_err(error)?;
                let rows: Vec<(i64, String, String)> = mstmt
                    .query_map([cid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .map_err(error)?
                    .collect::<rusqlite::Result<_>>()
                    .map_err(error)?;
                for (seq, role, text) in rows {
                    let is_user = role == "user";
                    events.push(json!({
                        "id": format!("msg:{cid}:{seq}"),
                        "at": seq,
                        "kind": if is_user { "message" } else { "reply" },
                        "fromLane": if is_user { "user" } else { cid },
                        "toLane": if is_user { cid } else { "user" },
                        "actor": if is_user { "You".to_owned() } else { name.clone() },
                        "engine": if is_user { "user".to_owned() } else { engine.clone() },
                        "summary": truncate_utf8(&text, 120),
                        "status": "completed",
                        "chatId": cid,
                        "room": rid,
                        "isRelay": false,
                        "isError": false,
                    }));
                }
            }
        }
    }
    Ok(())
}

fn query_tasks(db: &rusqlite::Connection, room: Option<&str>) -> Result<Vec<TaskRow>, String> {
    let mut stmt = db.prepare(
        "SELECT t.id, t.room, t.session, b.name, t.prompt, t.status, t.result, t.detail, t.at,
                mc.engine, d.parent, pb.name, pmc.engine, pt.at, mc.id
         FROM task t
         JOIN bot b ON b.id=t.bot
         LEFT JOIN managed_chat mc ON t.session='managed:' || mc.id
         LEFT JOIN delegation d ON d.child=t.id
         LEFT JOIN task pt ON pt.id=d.parent
         LEFT JOIN bot pb ON pb.id=pt.bot
         LEFT JOIN managed_chat pmc ON pt.session='managed:' || pmc.id
         WHERE (?1 IS NULL OR t.room=?1)
         ORDER BY t.at DESC, t.rowid DESC LIMIT 120",
    ).map_err(error)?;
    let rows = stmt.query_map([room], |r| {
        Ok(TaskRow {
            id: r.get(0)?,
            room: r.get(1)?,
            session: r.get(2)?,
            actor: r.get(3)?,
            prompt: r.get(4)?,
            status: r.get(5)?,
            result: r.get(6)?,
            detail: r.get(7)?,
            at: r.get(8)?,
            engine: r.get(9)?,
            parent_id: r.get(10)?,
            parent_actor: r.get(11)?,
            parent_engine: r.get(12)?,
            parent_at: r.get(13)?,
            chat_id: r.get(14)?,
        })
    }).map_err(error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(error)
}

fn infer_engine(session: &str) -> Option<&'static str> {
    let lower = session.to_ascii_lowercase();
    if lower.starts_with("claude") { Some("claude-code") }
    else if lower.starts_with("codex") { Some("codex") }
    else if lower.starts_with("antigravity") { Some("antigravity") }
    else if lower.starts_with("deepseek") { Some("deepseek") }
    else { None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn newest_tasks_remain_visible_when_the_timeline_is_full() {
        let dir = TempDir::new().unwrap();
        let store = Store::initialize(dir.path().join("ws.sqlite")).unwrap();
        let room = store.open_project(dir.path(), "recent").unwrap();
        store.create_chat(&room, "Codex", dir.path().to_str().unwrap(), "codex").unwrap();
        store.connect().unwrap().execute(
            "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<121)
             INSERT INTO task(id,room,bot,session,prompt,status,at)
             SELECT 'job-'||n,room,id,session,'Review','queued',n/2 FROM bot,seq WHERE room=?1 ORDER BY n",
            [&room],
        ).unwrap();
        let timeline = build(&store, Some(&room), None).unwrap();
        let events = timeline["events"].as_array().unwrap();
        assert_eq!(events.len(), 120);
        assert_eq!(events[0]["taskId"], "job-2");
        assert_eq!(events[119]["taskId"], "job-121");
    }

    #[test]
    fn builds_cross_agent_timeline_and_sidebar_pending_counts() {
        let dir = TempDir::new().unwrap();
        let store = Store::initialize(dir.path().join("ws.sqlite")).unwrap();
        let room = store.open_project(dir.path(), "storefront").unwrap();
        let claude = store.create_chat(&room, "Claude", dir.path().to_str().unwrap(), "claude-code").unwrap();
        let codex = store.create_chat(&room, "Codex", dir.path().to_str().unwrap(), "codex").unwrap();
        let members = store.snapshot(Some(&room)).unwrap()["members"].as_array().unwrap().clone();
        let claude_bot = members.iter().find(|m| m["session"] == format!("managed:{claude}")).unwrap()["id"].as_str().unwrap().to_owned();
        let codex_bot = members.iter().find(|m| m["session"] == format!("managed:{codex}")).unwrap()["id"].as_str().unwrap().to_owned();

        store.assign(&room, &claude_bot, "Fix retry", "t-root").unwrap();
        assert_eq!(store.claim().unwrap().unwrap().id, "t-root");
        store.record_delivery("t-root", "sent", None, None).unwrap();
        store.delegate("t-root", &format!("managed:{claude}"), &codex_bot, "Review pay.ts", "t-child").unwrap();
        assert_eq!(store.claim().unwrap().unwrap().id, "t-child");
        store.record_delivery("t-child", "sent", None, None).unwrap();
        store.report("t-child", &format!("managed:{codex}"), "completed", "Added idempotency key").unwrap();
        store.chat_state(&claude, "approval", Some("Run test"), Some(&json!({"token": "tk"}))).unwrap();

        let tl = build(&store, Some(&room), Some(&claude)).unwrap();
        assert!(tl["counts"]["all"].as_u64().unwrap() >= 4);
        assert!(tl["counts"]["relay"].as_u64().unwrap() >= 2);
        assert!(tl["lanes"].as_array().unwrap().len() >= 3);

        let sb = store.sidebar_projects().unwrap();
        let proj = &sb["projects"][0];
        assert_eq!(proj["pendingCount"], 1);
        assert!(proj["chats"].as_array().unwrap().len() == 2);
    }
}
