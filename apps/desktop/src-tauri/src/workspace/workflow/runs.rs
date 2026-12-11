use super::{nodes, release_gate, start, unlock, Node};
use crate::workspace::{
    bounded,
    store::{error, id, time, values},
    Store,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};

pub(super) fn list(store: &Store, room: &str) -> Result<Value, String> {
    let db = store.connect()?;
    let templates = values(
        &db,
        "SELECT json_object('id',id,'name',name,'spec',json(spec_json))
        FROM workflow_template ORDER BY name",
        [],
    )?;
    let runs = values(&db, "SELECT json_object('id',w.id,'name',t.name,'status',w.status,'nodes',json_extract(w.state_json,'$.nodes'))
        FROM workflow_run w JOIN workflow_template t ON t.id=w.template_id WHERE w.room=?1 ORDER BY w.rowid DESC LIMIT 30", [room])?;
    Ok(json!({"templates":templates,"runs":runs}))
}

pub(super) fn save(store: &Store, name: &str, spec: &Value) -> Result<Value, String> {
    super::validate(spec)?;
    let template = id();
    store
        .connect()?
        .execute(
            "INSERT INTO workflow_template(id,name,spec_json) VALUES(?1,?2,?3)",
            params![template, bounded(name, 120)?, bounded(&spec.to_string(), 64000)?],
        )
        .map_err(error)?;
    Ok(json!({"id":template}))
}

pub(super) fn create(store: &Store, room: &str, template: &str) -> Result<Value, String> {
    store.root(room)?;
    let db = store.connect()?;
    let spec: String = db
        .query_row(
            "SELECT spec_json FROM workflow_template WHERE id=?1",
            [template],
            |row| row.get(0),
        )
        .map_err(error)?;
    let spec: Value = serde_json::from_str(&spec).map_err(|error| error.to_string())?;
    let state = start(&spec)?;
    for node in nodes(&spec)? {
        if node.kind == "agent_task" {
            target(&db, room, &node)?;
        }
    }
    let run = id();
    db.execute("INSERT INTO workflow_run(id,room,template_id,status,state_json,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
        params![run,room,template,state["status"].as_str(),state.to_string(),time()]).map_err(error)?;
    store.touch_room(room);
    store.poke();
    Ok(json!({"id":run}))
}

fn target(db: &Connection, room: &str, node: &Node) -> Result<String, String> {
    db.query_row(
        "SELECT b.id FROM bot b LEFT JOIN role_preset p ON p.id=b.role_id WHERE b.room=?1 AND b.archived=0
        AND ((?2 IS NOT NULL AND b.id=?2) OR (?2 IS NULL AND (p.id=?3 OR p.name=?3))) ORDER BY b.id LIMIT 1",
        params![room, node.bot, node.role],
        |row| row.get(0),
    )
    .optional()
    .map_err(error)?
    .ok_or_else(|| format!("Choose an active member or assigned role for step {}.", node.id))
}

pub(super) fn resolve(
    store: &Store,
    service: &crate::workspace::managed::Service,
    room: &str,
    run: &str,
    gate: &str,
    approve: bool,
    summary: &str,
) -> Result<Value, String> {
    let mut db = store.connect()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    let data: String = tx
        .query_row(
            "SELECT state_json FROM workflow_run WHERE id=?1 AND room=?2 AND status='waiting_gate'",
            [run, room],
            |row| row.get(0),
        )
        .map_err(error)?;
    let mut state: Value = serde_json::from_str(&data).map_err(|error| error.to_string())?;
    if state["nodes"][gate]["status"] != "waiting_gate" {
        return Err("The gate was already resolved.".into());
    }
    let mut stop = Vec::new();
    if approve {
        release_gate(
            &state["spec"].clone(),
            &mut state,
            gate,
            super::super::memory::truncate_utf8(summary, 4000),
        )?;
    } else {
        state["status"] = json!("cancelled");
        state["nodes"][gate]["status"] = json!("cancelled");
        for (_, step) in state["nodes"].as_object().into_iter().flatten() {
            if let Some(task) = step["task"].as_str() {
                let session = tx
                    .query_row(
                        "UPDATE task SET status='cancelled' WHERE id=?1
                    AND status NOT IN ('completed','failed','closed','cancelled') RETURNING session",
                        [task],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()
                    .map_err(error)?;
                if let Some(session) = session {
                    stop.push((session, task.to_owned()));
                }
            }
            if let Some(job) = step["media"].as_str() {
                tx.execute(
                    "UPDATE media_job SET state='cancelled' WHERE id=?1 AND state='draft'",
                    [job],
                )
                .map_err(error)?;
            }
        }
    }
    persist(&tx, run, &state)?;
    tx.commit().map_err(error)?;
    for (session, task) in &stop {
        if let Some(chat) = session.strip_prefix("managed:") {
            let _ = service.stop_task(store, chat, task);
        }
    }
    store.touch_room(room);
    store.poke();
    Ok(state)
}

fn persist(db: &Connection, run: &str, state: &Value) -> Result<(), String> {
    db.execute(
        "UPDATE workflow_run SET status=?2,state_json=?3 WHERE id=?1",
        params![run, state["status"].as_str(), state.to_string()],
    )
    .map_err(error)?;
    Ok(())
}

pub(in super::super) fn tick(store: &Store) -> Result<(), String> {
    let rows = values(
        &store.connect()?,
        "SELECT json_object('id',id,'room',room) FROM workflow_run
        WHERE status IN ('running','waiting_gate') AND json_type(state_json,'$.spec')='object'",
        [],
    )?;
    for row in rows {
        if let (Some(run), Some(room)) = (row["id"].as_str(), row["room"].as_str()) {
            advance(store, run, room)?;
        }
    }
    Ok(())
}

fn advance(store: &Store, run: &str, room: &str) -> Result<(), String> {
    let mut db = store.connect()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    let Some(data) = tx
        .query_row(
            "SELECT state_json FROM workflow_run WHERE id=?1 AND status IN ('running','waiting_gate')",
            [run],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(error)?
    else {
        return Ok(());
    };
    let mut state: Value = serde_json::from_str(&data).map_err(|error| error.to_string())?;
    let original = state.clone();
    let nodes = nodes(&state["spec"])?;
    for node in &nodes {
        collect(&tx, &mut state["nodes"][&node.id])?;
    }
    unlock(&nodes, &mut state);
    if state["status"] != "failed" {
        for node in &nodes {
            let step = &mut state["nodes"][&node.id];
            if step["status"] != "ready" {
                continue;
            }
            if let Err(detail) = dispatch(&tx, room, node, step) {
                step["status"] = json!("failed");
                step["summary"] = json!(detail);
            }
        }
    }
    unlock(&nodes, &mut state);
    if state != original {
        persist(&tx, run, &state)?;
        tx.commit().map_err(error)?;
        store.touch_room(room);
    }
    Ok(())
}

fn collect(db: &Connection, step: &mut Value) -> Result<(), String> {
    let result = if let Some(task) = step["task"].as_str() {
        db.query_row(
            "SELECT status,COALESCE(result,detail,'') FROM task WHERE id=?1",
            [task],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(error)?
    } else if let Some(job) = step["media"].as_str() {
        db.query_row(
            "SELECT state,COALESCE(exported_path,file,detail,'') FROM media_job WHERE id=?1",
            [job],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(error)?
    } else {
        return Ok(());
    };
    let (status, summary) = result.unwrap_or_else(|| ("failed".into(), "Linked work was removed.".into()));
    if matches!(
        status.as_str(),
        "completed" | "failed" | "closed" | "cancelled" | "uncertain"
    ) {
        step["status"] = json!(if status == "completed" {
            "completed"
        } else {
            "failed"
        });
        step["summary"] = json!(summary);
    }
    Ok(())
}

fn dispatch(db: &Connection, room: &str, node: &Node, step: &mut Value) -> Result<(), String> {
    let prompt = step["prompt"]
        .as_str()
        .or(node.prompt.as_deref())
        .unwrap_or(&node.id);
    match node.kind.as_str() {
        "agent_task" => {
            let member = target(db, room, node)?;
            let task = id();
            db.execute(
                "INSERT INTO task(id,room,bot,session,prompt,status,at)
                SELECT ?1,room,id,session,?2,'queued',?3 FROM bot WHERE id=?4",
                params![task, prompt, time(), member],
            )
            .map_err(error)?;
            step["task"] = json!(task);
            step["status"] = json!("running");
        }
        "media_draft" => {
            let job = id();
            db.execute(
                "INSERT INTO media_job(id,room,kind,prompt,aspect) VALUES(?1,?2,'image',?3,'1:1')",
                params![job, room, prompt],
            )
            .map_err(error)?;
            step["media"] = json!(job);
            step["status"] = json!("running");
        }
        _ => {
            step["summary"] = json!(prompt);
            step["status"] = json!("completed");
        }
    }
    Ok(())
}
