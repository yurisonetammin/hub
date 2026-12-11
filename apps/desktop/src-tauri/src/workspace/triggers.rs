//! Five-field cron and a per-rule cooldown. Automation cannot re-enter itself.

mod scheduler;
pub(super) use scheduler::tick;

use chrono::{DateTime, Datelike, Duration, Timelike, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct Cooldown {
    last_at: Option<i64>,
    day: String,
    count: u32,
    gap_secs: i64,
    daily_max: u32,
}

impl Cooldown {
    pub fn new(gap_secs: i64, daily_max: u32) -> Self {
        Self { last_at: None, day: String::new(), count: 0, gap_secs, daily_max }
    }

    pub fn allow(&mut self, now: i64, day: &str) -> bool {
        if self.day != day {
            self.day = day.to_owned();
            self.count = 0;
        }
        if self.count >= self.daily_max {
            return false;
        }
        if self.last_at.is_some_and(|last| now.saturating_sub(last) < self.gap_secs) {
            return false;
        }
        self.last_at = Some(now);
        self.count += 1;
        true
    }
}

pub fn next_cron(expr: &str, after: DateTime<Utc>) -> Result<DateTime<Utc>, String> {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if fields.len() != 5 {
        return Err("Use a five-field cron expression.".into());
    }
    let mut cursor = after + Duration::seconds(60);
    cursor = cursor.with_second(0).and_then(|time| time.with_nanosecond(0)).unwrap_or(cursor);
    for _ in 0..(366 * 24 * 60) {
        if field(fields[0], cursor.minute())?
            && field(fields[1], cursor.hour())?
            && field(fields[2], cursor.day())?
            && field(fields[3], cursor.month())?
            && weekday(fields[4], cursor.weekday().num_days_from_sunday())?
        {
            return Ok(cursor);
        }
        cursor += Duration::minutes(1);
    }
    Err("That schedule has no upcoming time.".into())
}

fn field(spec: &str, value: u32) -> Result<bool, String> {
    if spec == "*" {
        return Ok(true);
    }
    if let Some(step) = spec.strip_prefix("*/") {
        let step: u32 = step.parse().map_err(|_| format!("Invalid cron step {spec}"))?;
        return Ok(step > 0 && value.is_multiple_of(step));
    }
    for part in spec.split(',') {
        if let Some((start, end)) = part.split_once('-') {
            let start: u32 = start.parse().map_err(|_| format!("Invalid cron range {spec}"))?;
            let end: u32 = end.parse().map_err(|_| format!("Invalid cron range {spec}"))?;
            if (start..=end).contains(&value) {
                return Ok(true);
            }
        } else {
            let exact: u32 = part.parse().map_err(|_| format!("Invalid cron field {spec}"))?;
            if exact == value {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn weekday(spec: &str, value: u32) -> Result<bool, String> {
    if spec == "*" {
        return Ok(true);
    }
    let normalized = if value == 0 { 7 } else { value };
    Ok(field(spec, value)? || field(spec, normalized)?)
}

#[derive(Deserialize, serde::Serialize)]
pub struct TriggerSpec {
    pub cron: Option<String>,
    #[serde(default)]
    pub cooldown_secs: u64,
    #[serde(default = "default_cap")]
    pub daily_max: u32,
}

fn default_cap() -> u32 { 24 }

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Command {
    Next { expr: String },
    List { room: String },
    Save { room: String, id: Option<String>, name: String, bot: String, prompt: String, spec: TriggerSpec, enabled: bool },
    Delete { room: String, id: String },
}

pub(crate) fn command(store: &super::store::Store, action: Command) -> Result<Value, String> {
    match action {
        Command::List { room } => scheduler::list(store, &room),
        Command::Save { room, id, name, bot, prompt, spec, enabled } =>
            scheduler::save(store, &room, id.as_deref(), scheduler::RuleInput { name, bot, prompt, spec, enabled }),
        Command::Delete { room, id } => scheduler::delete(store, &room, &id),
        Command::Next { expr } => {
            let next = next_cron(&expr, Utc::now())?;
            Ok(json!({ "next": next.to_rfc3339(), "sandbox": safe_prompt("{{event}}", "manual").get("sandbox").cloned() }))
        }
    }
}

pub fn safe_prompt(template: &str, body: &str) -> Value {
    json!({ "prompt": template.replace("{{event}}", body), "sandbox": "read-only", "approval": "on-request" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn cron_lands_on_the_next_midnight_and_cooldown_rejects_a_repeat() {
        let after = Utc.with_ymd_and_hms(2026, 12, 9, 15, 30, 1).unwrap();
        let next = next_cron("0 0 * * *", after).unwrap();
        assert_eq!((next.hour(), next.minute(), next.day()), (0, 0, 10));
        let quarter = next_cron("*/15 * * * *", after).unwrap();
        assert_eq!(quarter.minute() % 15, 0);
        assert!(quarter > after);
        let mut gate = Cooldown::new(60, 2);
        assert!(gate.allow(1_000, "2026-12-09"));
        assert!(!gate.allow(1_030, "2026-12-09"));
        assert!(gate.allow(1_060, "2026-12-09"));
        assert!(!gate.allow(1_200, "2026-12-09"));
    }
}
