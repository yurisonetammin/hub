use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogSession {
    pub id: String,
    pub status: String,
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub a2a: bool,
    pub child: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogRollup {
    pub sessions: u32,
    pub missing_tokens: u32,
    pub a2a: u32,
    pub verified: bool,
}

pub fn parse_command_code(text: &str) -> LogRollup {
    rollup(parse_lines(text, "command"), false)
}

pub fn parse_prime_transcripts(text: &str) -> LogRollup {
    rollup(parse_lines(text, "prime"), true)
}

pub fn parse_muse_log(text: &str) -> LogRollup {
    rollup(parse_lines(text, "muse"), false)
}

pub fn read_log(kind: &str, text: &str) -> super::cards::LogSummary {
    let rollup = match kind {
        "prime" => parse_prime_transcripts(text),
        "muse" => parse_muse_log(text),
        _ => parse_command_code(text),
    };
    super::cards::LogSummary {
        sessions: rollup.sessions,
        missing_tokens: rollup.missing_tokens,
        a2a: rollup.a2a,
        verified: rollup.verified,
    }
}

pub fn parse_manus_tasks(text: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    value
        .get("tasks")
        .and_then(|tasks| tasks.as_array())
        .map(|tasks| {
            tasks
                .iter()
                .filter_map(|task| task.get("id").and_then(|id| id.as_str()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_lines(text: &str, kind: &str) -> Vec<LogSession> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if let Some(session) = read_session(&value, kind) {
            out.push(session);
        }
    }
    out
}

fn read_session(value: &Value, kind: &str) -> Option<LogSession> {
    let id = str_field(value, &["id", "session_id", "sessionId"])?;
    let parent = str_field(value, &["parent_id", "parentId"]).unwrap_or_default();
    let (input, output) = tokens(value, kind);
    Some(LogSession {
        id,
        status: str_field(value, &["status", "state", "hook"]).unwrap_or_else(|| "unknown".into()),
        input,
        output,
        a2a: value.get("manager").and_then(|item| item.as_str()) == Some("a2a"),
        child: !parent.is_empty(),
    })
}

fn tokens(value: &Value, kind: &str) -> (Option<u64>, Option<u64>) {
    let usage = match kind {
        "muse" => value.get("tokens").unwrap_or(value),
        _ => value.get("usage").unwrap_or(value),
    };
    let input_key = if kind == "muse" { "prompt" } else { "input" };
    let output_key = if kind == "muse" { "completion" } else { "output" };
    (
        usage.get(input_key).and_then(|item| item.as_u64()),
        usage.get(output_key).and_then(|item| item.as_u64()),
    )
}

fn rollup(mut sessions: Vec<LogSession>, separate_a2a: bool) -> LogRollup {
    sessions.sort_by(|left, right| left.id.cmp(&right.id));
    sessions.dedup_by(|left, right| left.id == right.id);
    let a2a = sessions.iter().filter(|session| session.a2a).count() as u32;
    let counted = sessions.iter().filter(|session| {
        !session.child && (!separate_a2a || !session.a2a)
    });
    let mut rollup = LogRollup { verified: !sessions.is_empty(), a2a, ..LogRollup::default() };
    for session in counted {
        rollup.sessions += 1;
        if session.input.is_none() && session.output.is_none() {
            rollup.missing_tokens += 1;
        }
    }
    rollup
}

fn str_field(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(|item| item.as_str()))
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}
