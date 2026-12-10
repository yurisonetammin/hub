use chrono::{Datelike, TimeZone, Utc};
use rusqlite::{params, Connection};

use super::{error, Store};

pub fn quota_status(used_pct: f64, warn_pct: u8) -> &'static str {
    if !used_pct.is_finite() {
        return "ok";
    }
    if used_pct >= 99.5 {
        "exhausted"
    } else if used_pct >= f64::from(warn_pct) {
        "warning"
    } else {
        "ok"
    }
}

fn day_start_ms() -> i64 {
    let now = Utc::now();
    Utc.with_ymd_and_hms(now.year(), now.month(), now.day(), 0, 0, 0).single().map(|time| time.timestamp_millis()).unwrap_or(0)
}

pub fn enforce(db: &Connection) -> Result<(), String> {
    let start = day_start_ms();
    let mut statement = db.prepare("SELECT room, daily_budget_usd, task_budget_usd FROM room_policy WHERE daily_budget_usd IS NOT NULL OR task_budget_usd IS NOT NULL").map_err(error)?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<f64>>(1)?, row.get::<_, Option<f64>>(2)?))).map_err(error)?;
    for row in rows {
        let (room, daily, task_budget) = row.map_err(error)?;
        let spent: f64 = db.query_row("SELECT COALESCE(SUM(cost_usd),0) FROM task WHERE room=?1 AND at>=?2", params![room, start], |row| row.get(0)).map_err(error)?;
        let task_over: bool = task_budget.is_some_and(|limit| {
            db.query_row("SELECT EXISTS(SELECT 1 FROM task WHERE room=?1 AND cost_usd>=?2)", params![room, limit], |row| row.get(0)).unwrap_or(false)
        });
        if daily.is_some_and(|limit| spent >= limit) || task_over {
            db.execute("UPDATE room_policy SET paused=1 WHERE room=?1", [&room]).map_err(error)?;
        }
    }
    Ok(())
}

impl Store {
    #[allow(dead_code)]
    pub fn note_cost(&self, task: &str, cost: f64, tokens_in: i64, tokens_out: i64, tokens_cache: i64) -> Result<(), String> {
        self.connect()?.execute(
            "UPDATE task SET cost_usd=?2, tokens_in=?3, tokens_out=?4, tokens_cache=?5 WHERE id=?1",
            params![task, cost, tokens_in, tokens_out, tokens_cache],
        ).map_err(error)?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn set_budgets(&self, room: &str, daily: Option<f64>, task_budget: Option<f64>) -> Result<(), String> {
        self.connect()?.execute(
            "INSERT INTO room_policy(room,daily_budget_usd,task_budget_usd) VALUES(?1,?2,?3)
             ON CONFLICT(room) DO UPDATE SET daily_budget_usd=excluded.daily_budget_usd, task_budget_usd=excluded.task_budget_usd",
            params![room, daily, task_budget],
        ).map_err(error)?;
        Ok(())
    }
}
