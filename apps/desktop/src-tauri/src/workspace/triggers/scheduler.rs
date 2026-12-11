use chrono::{Local, Utc};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};

use super::{next_cron, safe_prompt, Cooldown, TriggerSpec};
use crate::workspace::{
    bounded,
    store::{error, id, time, values},
    Store,
};

pub(super) struct RuleInput {
    pub name: String,
    pub bot: String,
    pub prompt: String,
    pub spec: TriggerSpec,
    pub enabled: bool,
}

pub(super) fn list(store: &Store, room: &str) -> Result<Value, String> {
    let db = store.connect()?;
    let members = values(
        &db,
        "SELECT json_object('id',b.id,'name',b.name) FROM bot b JOIN managed_chat c
        ON b.session='managed:' || c.id WHERE b.room=?1 AND b.archived=0 AND c.engine='codex'
        AND c.sandbox_mode='read-only' AND c.approval_policy='never' ORDER BY b.name",
        [room],
    )?;
    let rules = values(&db, "SELECT json_object('id',id,'name',name,'bot',target_bot,'prompt',prompt_template,
        'spec',CASE WHEN json_valid(spec_json) THEN json(spec_json) ELSE json('{}') END,'enabled',enabled,'next',next_run_at) FROM trigger_rule WHERE room=?1 ORDER BY name", [room])?;
    let history = values(&db, "SELECT json_object('id',r.id,'name',t.name,'status',COALESCE(k.status,r.status),'at',r.at,
        'detail',COALESCE(k.detail,r.detail),'task',r.task_id) FROM trigger_run r JOIN trigger_rule t ON t.id=r.rule_id
        LEFT JOIN task k ON k.id=r.task_id WHERE t.room=?1 ORDER BY r.at DESC LIMIT 30", [room])?;
    Ok(json!({"rules":rules,"members":members,"history":history}))
}

pub(super) fn save(store: &Store, room: &str, rule: Option<&str>, input: RuleInput) -> Result<Value, String> {
    let RuleInput {
        name,
        bot,
        prompt,
        spec,
        enabled,
    } = input;
    let expr = spec.cron.as_deref().ok_or("Enter a cron expression.")?;
    let next = next_cron(expr, Utc::now())?.timestamp();
    if !(60..=86400).contains(&spec.cooldown_secs) || !(1..=1440).contains(&spec.daily_max) {
        return Err("Choose a cooldown of 60–86400 seconds and a daily limit of 1–1440.".into());
    }
    let db = store.connect()?;
    if destination(&db, room, &bot)?.is_none() {
        return Err("Choose a read-only Codex session with approval set to never.".into());
    }
    let name = bounded(&name, 80)?;
    let prompt = bounded(&prompt, 12000)?;
    let spec_json = serde_json::to_string(&spec).map_err(|error| error.to_string())?;
    match rule {
        Some(rule) => {
            let changed = db
                .execute(
                    "UPDATE trigger_rule SET name=?3,spec_json=?4,target_bot=?5,prompt_template=?6,
                enabled=?7,next_run_at=?8,cooldown_secs=?9 WHERE room=?1 AND id=?2",
                    params![
                        room,
                        rule,
                        name,
                        spec_json,
                        bot,
                        prompt,
                        enabled,
                        next,
                        spec.cooldown_secs as i64
                    ],
                )
                .map_err(error)?;
            if changed == 0 {
                return Err("That trigger rule is no longer available.".into());
            }
        }
        None => {
            db.execute("INSERT INTO trigger_rule(id,room,kind,name,spec_json,target_bot,prompt_template,enabled,next_run_at,cooldown_secs)
                VALUES(?1,?2,'cron',?3,?4,?5,?6,?7,?8,?9)",
                params![id(),room,name,spec_json,bot,prompt,enabled,next,spec.cooldown_secs as i64]).map_err(error)?;
        }
    }
    store.poke();
    list(store, room)
}

pub(super) fn delete(store: &Store, room: &str, rule: &str) -> Result<Value, String> {
    let mut db = store.connect()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    tx.execute(
        "DELETE FROM trigger_run WHERE rule_id IN (SELECT id FROM trigger_rule WHERE room=?1 AND id=?2)",
        [room, rule],
    )
    .map_err(error)?;
    tx.execute("DELETE FROM trigger_rule WHERE room=?1 AND id=?2", [room, rule])
        .map_err(error)?;
    tx.commit().map_err(error)?;
    list(store, room)
}

fn destination(db: &Connection, room: &str, bot: &str) -> Result<Option<String>, String> {
    db.query_row(
        "SELECT b.session FROM bot b JOIN managed_chat c ON b.session='managed:' || c.id
        WHERE b.room=?1 AND b.id=?2 AND b.archived=0 AND c.engine='codex'
        AND c.sandbox_mode='read-only' AND c.approval_policy='never'",
        [room, bot],
        |row| row.get(0),
    )
    .optional()
    .map_err(error)
}

pub(in super::super) fn tick(store: &Store) -> Result<(), String> {
    let now = Utc::now();
    let day = now.with_timezone(&Local).format("%Y-%m-%d").to_string();
    let mut db = store.connect()?;
    let mut tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    let due = values(
        &tx,
        "SELECT json_object('id',id,'room',room,'spec',CASE WHEN json_valid(spec_json) THEN json(spec_json) ELSE NULL END,'bot',target_bot,
        'template',prompt_template,'last',last_run_at,'day',day_key,'count',day_count)
        FROM trigger_rule WHERE enabled=1 AND kind='cron' AND next_run_at<=?1",
        [now.timestamp()],
    )?;
    let mut rooms = Vec::new();
    for rule in due {
        let rule_id = rule["id"].as_str().unwrap_or("");
        let mut savepoint = tx.savepoint().map_err(error)?;
        match dispatch(&savepoint, &rule, now, &day) {
            Ok(changed) => {
                savepoint.commit().map_err(error)?;
                if changed {
                    rooms.push(rule["room"].as_str().unwrap_or_default().to_owned());
                }
            }
            Err(detail) => {
                savepoint.rollback().map_err(error)?;
                savepoint.commit().map_err(error)?;
                // A malformed rule or a failed insert must not consume a run or block its peers.
                let history = tx.execute(
                    "INSERT INTO trigger_run(id,rule_id,status,detail,at) VALUES(?1,?2,'failed',?3,?4)",
                    params![id(), rule_id, detail, time()],
                );
                let retry = tx.execute("UPDATE trigger_rule SET next_run_at=?2 WHERE id=?1",
                    params![rule_id, now.timestamp() + 300]);
                if history.is_err() || retry.is_err() {
                    tracing::warn!(rule = rule_id, "Could not persist trigger scheduling failure");
                }
            }
        }
    }
    tx.commit().map_err(error)?;
    for room in rooms {
        store.touch_room(&room);
    }
    Ok(())
}

fn dispatch(tx: &Connection, rule: &Value, now: chrono::DateTime<Utc>, day: &str) -> Result<bool, String> {
    let rule_id = rule["id"].as_str().unwrap_or("");
    let room = rule["room"].as_str().unwrap_or("");
    let spec: TriggerSpec =
        serde_json::from_value(rule["spec"].clone()).map_err(|error| error.to_string())?;
    let next = next_cron(spec.cron.as_deref().unwrap_or(""), now)?.timestamp();
    tx.execute(
        "UPDATE trigger_rule SET next_run_at=?2 WHERE id=?1",
        params![rule_id, next],
    )
    .map_err(error)?;
    let mut gate = Cooldown::new(spec.cooldown_secs as i64, spec.daily_max);
    gate.last_at = rule["last"].as_i64();
    gate.day = rule["day"].as_str().unwrap_or("").into();
    gate.count = rule["count"].as_u64().unwrap_or(0) as u32;
    if !gate.allow(now.timestamp(), day) {
        return Ok(false);
    }
    let bot = rule["bot"].as_str().unwrap_or("");
    let session = destination(tx, room, bot)?;
    let mut task = None;
    if let Some(session) = session {
        let request = id();
        let prompt = safe_prompt(rule["template"].as_str().unwrap_or(""), &now.to_rfc3339());
        tx.execute("INSERT INTO task(id,room,bot,session,prompt,status,at,read_only) VALUES(?1,?2,?3,?4,?5,'queued',?6,1)",
            params![request,room,bot,session,prompt["prompt"].as_str(),time()]).map_err(error)?;
        task = Some(request);
    }
    let (status, detail) = if task.is_some() {
        ("queued", None)
    } else {
        ("failed", Some("The read-only target is no longer available."))
    };
    tx.execute(
        "INSERT INTO trigger_run(id,rule_id,status,task_id,detail,at) VALUES(?1,?2,?3,?4,?5,?6)",
        params![id(), rule_id, status, task, detail, time()],
    )
    .map_err(error)?;
    tx.execute(
        "UPDATE trigger_rule SET last_run_at=?2,day_count=?3,day_key=?4 WHERE id=?1",
        params![rule_id, now.timestamp(), gate.count, day],
    )
    .map_err(error)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn invalid_due_rule_is_recorded_without_blocking_a_valid_rule() {
        let dir = TempDir::new().unwrap();
        let store = Store::initialize(dir.path().join("workspace.sqlite")).unwrap();
        let room = store.open_project(dir.path(),"Main").unwrap();
        let chat = store.create_chat(&room,"Reviewer",dir.path().to_str().unwrap(),"codex").unwrap();
        store.save_chat_prefs(&chat,None,None,"read-only","never").unwrap();
        let snap = store.snapshot(Some(&room)).unwrap();
        let bot = snap["members"][0]["id"].as_str().unwrap();
        let db = store.connect().unwrap();
        let valid = serde_json::json!({"cron":"* * * * *","cooldown_secs":60,"daily_max":1}).to_string();
        let invalid = serde_json::json!({"cron":"bad","cooldown_secs":60,"daily_max":1}).to_string();
        for (rule, spec) in [("bad",invalid.as_str()),("broken-json","{"),("good",valid.as_str())] {
            db.execute("INSERT INTO trigger_rule(id,room,kind,name,spec_json,target_bot,prompt_template,next_run_at)
                VALUES(?1,?2,'cron',?1,?3,?4,'run',0)",params![rule,room,spec,bot]).unwrap();
        }
        tick(&store).unwrap();
        assert_eq!(store.claim().unwrap().unwrap().prompt,"run");
        let failures: i64 = db.query_row("SELECT count(*) FROM trigger_run WHERE status='failed'",[],|row| row.get(0)).unwrap();
        assert_eq!(failures,2);
    }

    #[test]
    fn scheduler_persists_a_single_read_only_assignment_per_due_rule() {
        let dir = TempDir::new().unwrap();
        let store = Store::initialize(dir.path().join("workspace.sqlite")).unwrap();
        let room = store.open_project(dir.path(), "Main").unwrap();
        let chat = store
            .create_chat(&room, "Reviewer", dir.path().to_str().unwrap(), "codex")
            .unwrap();
        let bot = store.snapshot(Some(&room)).unwrap()["members"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let input = || RuleInput {
            name: "Review".into(),
            bot: bot.clone(),
            prompt: "Review {{event}}".into(),
            spec: TriggerSpec {
                cron: Some("* * * * *".into()),
                cooldown_secs: 60,
                daily_max: 1,
            },
            enabled: true,
        };
        assert!(save(&store, &room, None, input()).is_err());
        store
            .save_chat_prefs(&chat, None, None, "read-only", "never")
            .unwrap();
        let state = save(&store, &room, None, input()).unwrap();
        let rule = state["rules"][0]["id"].as_str().unwrap();
        let db = store.connect().unwrap();
        for _ in 0..2 {
            db.execute("UPDATE trigger_rule SET next_run_at=0 WHERE id=?1", [rule])
                .unwrap();
            tick(&store).unwrap();
        }
        assert_eq!(
            list(&store, &room).unwrap()["history"].as_array().unwrap().len(),
            1
        );
        let task = store.claim().unwrap().unwrap();
        assert!(task.read_only);
        assert!(task.prompt.starts_with("Review "));
        assert!(store.claim().unwrap().is_none());
    }
}
