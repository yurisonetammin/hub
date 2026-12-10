//! The latest user prompt in a session, used to tell a handoff from a new request.
use hud_core::{agents::codex::{filter::is_real_user_text, providers::discover_codex_homes}, agents::types::ScanContext, AgentKind, SessionView};
use serde_json::Value;
use std::{fs, io::{Read, Seek, SeekFrom}, path::{Path, PathBuf}};

pub(super) fn turn_started_at(session: &SessionView) -> Option<i64> {
    let path = transcript(session)?;
    let text = tail(&path, 512 * 1024)?;
    let mut found = None;
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else { continue };
        if let Some(at) = turn_mark(session.agent, &value) { found = Some(at); }
    }
    found
}

fn turn_mark(agent: AgentKind, value: &Value) -> Option<i64> {
    match agent {
        AgentKind::Codex if value["type"] == "event_msg" && value["payload"]["type"] == "task_started" => stamp(&value["timestamp"]),
        AgentKind::DeepSeek if value["type"] == "turn/start" => stamp(&value["time"]).or_else(|| stamp(&value["data"]["time"])),
        _ => None,
    }
}

fn stamp(value: &Value) -> Option<i64> {
    value.as_i64().filter(|at| *at > 1_000_000_000_000).or_else(|| {
        value.as_str().and_then(|text| text.parse::<i64>().ok().filter(|at| *at > 1_000_000_000_000)
            .or_else(|| chrono::DateTime::parse_from_rfc3339(text).ok().map(|time| time.timestamp_millis())))
    })
}

pub(super) fn latest_prompt(session: &SessionView) -> Option<String> {
    let path = transcript(session)?;
    let text = tail(&path, 512 * 1024)?;
    let mut found = None;
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else { continue };
        if let Some(prompt) = user_text(session.agent, &value) {
            found = Some(prompt);
        }
    }
    found.filter(|prompt| !prompt.trim().is_empty())
}

pub(super) fn saw_prompt(session: &SessionView, digest: &str, after: i64) -> bool {
    if digest.is_empty() { return false; }
    transcript(session).and_then(|path| tail(&path, 512 * 1024)).is_some_and(|text| {
        text.lines().rev().filter_map(|line| serde_json::from_str::<Value>(line).ok()).any(|value| {
            stamp(&value["timestamp"]).is_some_and(|at| at >= after)
                && user_text(session.agent, &value).is_some_and(|prompt| super::journal::fingerprint(prompt.trim().as_bytes()) == digest)
        })
    })
}

fn user_text(agent: AgentKind, value: &Value) -> Option<String> {
    match agent {
        AgentKind::Codex => codex_prompt(value),
        AgentKind::ClaudeCode => claude_prompt(value),
        AgentKind::DeepSeek => deepseek_prompt(value),
        _ => generic_prompt(value),
    }
}

fn codex_prompt(value: &Value) -> Option<String> {
    let payload = &value["payload"];
    let text = match value["type"].as_str()? {
        "event_msg" if payload["type"] == "user_message" => payload["message"].as_str()?.to_owned(),
        "event_msg" if payload["type"] == "item_completed" && payload["item"]["type"] == "UserMessage" => {
            payload["item"]["content"].as_array()?.iter().filter(|part| part["type"] == "text")
                .filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n")
        }
        "response_item" if payload["type"] == "message" && payload["role"] == "user" => {
            payload["content"].as_array()?.iter().filter(|part| part["type"] == "input_text")
                .filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n")
        }
        _ => return None,
    };
    is_real_user_text(&text).then_some(text)
}

fn claude_prompt(value: &Value) -> Option<String> {
    if value["type"] != "user" || value.get("isSidechain") == Some(&Value::Bool(true)) {
        return None;
    }
    text_of(&value["message"]["content"]).or_else(|| text_of(&value["message"]))
}

fn deepseek_prompt(value: &Value) -> Option<String> {
    if value["type"] != "user/message" {
        return None;
    }
    text_of(&value["data"]["content"]).or_else(|| text_of(&value["data"]))
}

fn generic_prompt(value: &Value) -> Option<String> {
    let role = value["role"].as_str().or_else(|| value["type"].as_str()).unwrap_or("");
    if !matches!(role, "user" | "human") {
        return None;
    }
    text_of(&value["content"]).or_else(|| value["text"].as_str().map(str::to_owned))
}

fn text_of(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    let parts = value.as_array().or_else(|| value["content"].as_array())?;
    let text = parts.iter().filter_map(|part| part["text"].as_str().or_else(|| part.as_str()))
        .collect::<Vec<_>>().join("\n");
    (!text.is_empty()).then_some(text)
}

fn transcript(session: &SessionView) -> Option<PathBuf> {
    let id = session.id.rsplit(':').next().unwrap_or(session.id.as_str());
    match session.agent {
        AgentKind::Codex => codex_file(id, session.started_at_ms),
        AgentKind::ClaudeCode => find_named(claude_roots(), &format!("{id}.jsonl")),
        AgentKind::DeepSeek => dsh_roots().into_iter().map(|root| root.join("sessions").join(format!("{id}.jsonl"))).find(|path| path.is_file()),
        _ => None,
    }
}

fn codex_file(id: &str, started_at_ms: i64) -> Option<PathBuf> {
    let homes = discover_codex_homes(&ScanContext::from_env(Vec::new(), chrono::Utc::now().timestamp_millis()));
    let needles = [format!("-{id}.jsonl"), format!("-{id}.jsonl.zst"), format!("-{id}.jsonl.zstd")];
    let today = chrono::Utc::now().date_naive();
    let started_date = chrono::DateTime::from_timestamp_millis(started_at_ms).map(|at| at.date_naive());
    homes.into_iter().find_map(|home| {
        (0..14).find_map(|day| {
            let date = today - chrono::Duration::days(day);
            let dir = home.join("sessions").join(date.format("%Y/%m/%d").to_string());
            find_any(&dir, &needles)
        }).or_else(|| {
            started_date.and_then(|start| {
                [-1, 0, 1].into_iter().find_map(|offset| {
                    let date = start + chrono::Duration::days(offset);
                    let dir = home.join("sessions").join(date.format("%Y/%m/%d").to_string());
                    find_any(&dir, &needles)
                })
            })
        })
    })
}

fn find_any(directory: &Path, suffixes: &[String]) -> Option<PathBuf> {
    fs::read_dir(directory).ok()?.flatten().map(|entry| entry.path()).find(|path| {
        path.file_name().and_then(|name| name.to_str()).is_some_and(|name| suffixes.iter().any(|suffix| name.ends_with(suffix.as_str())))
    })
}

fn find_named(roots: Vec<PathBuf>, name: &str) -> Option<PathBuf> {
    let mut pending = roots;
    let mut seen = 0;
    while let Some(dir) = pending.pop() {
        if seen > 4_000 { break; }
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            let path = entry.path();
            if path.file_name().and_then(|name| name.to_str()) == Some(name) && path.is_file() {
                return Some(path);
            }
            if path.is_dir() { pending.push(path); }
        }
    }
    None
}

fn claude_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR") { roots.push(PathBuf::from(dir).join("projects")); }
    if let Some(home) = super::clients::user_home() { roots.push(home.join(".claude").join("projects")); }
    roots
}

fn dsh_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(dir) = std::env::var_os("DSH_HOME").filter(|dir| !dir.is_empty()) { roots.push(PathBuf::from(dir)); }
    if let Some(home) = super::clients::user_home() { roots.push(home.join(".dsh")); }
    roots
}

fn tail(path: &Path, limit: u64) -> Option<String> {
    let (mut bytes, truncated) = if matches!(path.extension().and_then(|ext| ext.to_str()), Some("zst" | "zstd")) {
        let decoder = zstd::stream::read::Decoder::new(fs::File::open(path).ok()?).ok()?;
        let mut bytes = Vec::new();
        decoder.take(16 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
        let limit = limit as usize;
        let truncated = bytes.len() > limit;
        if truncated {
            bytes.drain(..bytes.len() - limit);
        }
        (bytes, truncated)
    } else {
        let mut file = fs::File::open(path).ok()?;
        let len = file.metadata().ok()?.len();
        let truncated = len > limit;
        if truncated { file.seek(SeekFrom::Start(len - limit)).ok()?; }
        let mut bytes = Vec::new();
        file.take(limit).read_to_end(&mut bytes).ok()?;
        (bytes, truncated)
    };
    if truncated {
        if let Some(split) = bytes.iter().position(|byte| *byte == b'\n') {
            bytes.drain(..=split);
        }
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn tail_caps_zst_decompression_and_keeps_last_limit_bytes() {
        let directory = crate::test_support::TempDir::new().unwrap();
        let path = directory.path().join("rollout.jsonl.zst");
        let mut encoder = zstd::stream::write::Encoder::new(fs::File::create(&path).unwrap(), 1).unwrap();
        for idx in 0..200 {
            writeln!(encoder, r#"{{"line":{idx},"pad":"0123456789abcdef0123456789abcdef"}}"#).unwrap();
        }
        encoder.finish().unwrap();

        let text = tail(&path, 512).unwrap();
        assert!(text.len() <= 512);
        assert!(text.contains(r#""line":199"#));
        assert!(!text.contains(r#""line":0"#));
    }
}
