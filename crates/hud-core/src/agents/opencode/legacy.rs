use crate::agents::common::{is_local_provider_url, make_event_key, project_from_cwd};
use crate::agents::opencode::sqlite::reply_time;
use crate::agents::types::{ScanOutput, SessionDelta, TrackerState, UsageDelta};
use crate::protocol::{AgentKind, SessionStatus};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_MESSAGE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyMessage {
    id: String,
    #[serde(rename = "sessionID")]
    session: String,
    role: Option<String>,
    #[serde(default)]
    time: Value,
    #[serde(default)]
    tokens: Value,
    #[serde(rename = "modelID")]
    model_id: Option<String>,
    #[serde(rename = "providerID")]
    provider: Option<String>,
    #[serde(default)]
    model: Value,
    #[serde(default)]
    path: Value,
    #[serde(default)]
    finish: Value,
}

#[derive(Default)]
struct LegacySessionInfo {
    title: Option<String>,
    directory: Option<String>,
    parent_id: Option<String>,
}

/// Scans legacy OpenCode JSON storage (`<data_dir>/storage/message/**/*.json`
/// and optional `storage/session/**/*.json`).
pub fn scan_legacy_dir(data_dir: &Path, tracker: &mut TrackerState) -> ScanOutput {
    let message_root = data_dir.join("storage").join("message");
    if !message_root.is_dir() {
        return ScanOutput::default();
    }
    let session_meta = load_legacy_sessions(&data_dir.join("storage").join("session"));
    let mut files = Vec::new();
    collect_json_files(&message_root, &mut files, 3);

    let mut out = ScanOutput::default();
    let mut session_agg: HashMap<String, SessionDelta> = HashMap::new();

    for path in files {
        let Some((usage, delta)) = parse_legacy_message(&path, &session_meta) else {
            continue;
        };
        if let Some(u) = usage {
            if tracker.seen_ids.insert(u.event_key.clone()) {
                out.usages.push(u);
            }
        }
        let sid = delta.session_id.clone();
        session_agg
            .entry(sid)
            .and_modify(|existing| {
                if delta.updated_at_ms >= existing.updated_at_ms {
                    *existing = delta.clone();
                }
            })
            .or_insert(delta);
    }

    for delta in session_agg.into_values() {
        let fp = format!(
            "{}:{}",
            delta.updated_at_ms,
            delta.model.as_deref().unwrap_or("")
        );
        let key = format!("oc:legacy:{}", delta.session_id);
        if tracker.custom_kv.get(&key).map(String::as_str) != Some(fp.as_str()) {
            tracker.custom_kv.insert(key, fp);
            out.sessions.push(delta);
        }
    }
    out
}

fn parse_legacy_message(
    path: &Path,
    sessions: &HashMap<String, LegacySessionInfo>,
) -> Option<(Option<UsageDelta>, SessionDelta)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_MESSAGE_BYTES {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let msg: LegacyMessage = serde_json::from_reader(std::io::BufReader::new(file)).ok()?;
    if msg.role.as_deref() != Some("assistant") || !msg.tokens.is_object() {
        return None;
    }
    let at_ms = msg.time["created"].as_i64().filter(|n| *n > 0)?;
    let completed_ms = msg.time["completed"].as_i64().filter(|n| *n > 0);
    let updated_ms = completed_ms.unwrap_or(at_ms).max(at_ms);

    let model = msg
        .model_id
        .as_deref()
        .or_else(|| msg.model["id"].as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown")
        .to_string();
    let provider = msg
        .provider
        .as_deref()
        .or_else(|| msg.model["providerID"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let info = sessions.get(&msg.session);
    let cwd = info
        .and_then(|s| s.directory.clone())
        .or_else(|| msg.path["root"].as_str().map(str::to_string))
        .or_else(|| msg.path["cwd"].as_str().map(str::to_string));
    let title = info.and_then(|s| s.title.clone());
    let parent_id = info
        .and_then(|s| s.parent_id.as_deref())
        .map(|p| format!("opencode:{p}"));

    let session_id = format!("opencode:{}", msg.session);
    let duration_ms = reply_time(&msg.finish, &msg.time);
    let num = |v: &Value| v.as_u64().unwrap_or(0);
    let input = num(&msg.tokens["input"]);
    let output = num(&msg.tokens["output"]);
    let reasoning = num(&msg.tokens["reasoning"]);
    let cache_read = num(&msg.tokens["cache"]["read"]);
    let cache_write = num(&msg.tokens["cache"]["write"]);

    let usage = (input + output + reasoning + cache_read + cache_write > 0).then(|| UsageDelta { tools: Vec::new(),
        event_key: make_event_key(AgentKind::OpenCode, &session_id, Some(&msg.id), "opencode", 0),
        timestamp_ms: at_ms,
        agent: AgentKind::OpenCode,
        session_id: session_id.clone(),
        project: project_from_cwd(AgentKind::OpenCode, cwd.as_deref()),
        model: model.clone(),
        input_tokens: input,
        output_tokens: output,
        reasoning_tokens: reasoning,
        cache_read_tokens: cache_read,
        cache_write_tokens: cache_write,
        model_provider: provider.clone(),
        is_local_free: provider.as_deref().is_some_and(is_local_provider_url),
        duration_ms,
        context_window: None,
        compacted: false,
    });

    let mut delta = SessionDelta::new(
        AgentKind::OpenCode,
        session_id,
        SessionStatus::Done,
        "OpenCode 回合已完成",
        updated_ms,
    );
    delta.cwd = cwd;
    delta.title_hint = title;
    delta.parent_session_id = parent_id;
    delta.model = (model != "Unknown").then_some(model);
    delta.last_duration_ms = duration_ms;
    delta.client_surface = Some("CLI".to_string());
    Some((usage, delta))
}

fn load_legacy_sessions(root: &Path) -> HashMap<String, LegacySessionInfo> {
    let mut map = HashMap::new();
    if !root.is_dir() {
        return map;
    }
    let mut files = Vec::new();
    collect_json_files(root, &mut files, 3);
    for path in files {
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some(id) = v["id"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let title = v["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| {
                !s.is_empty()
                    && !((s.starts_with("New session - ") || s.starts_with("Child session - "))
                        && s.ends_with('Z'))
            })
            .map(str::to_string);
        map.insert(
            id.to_string(),
            LegacySessionInfo {
                title,
                directory: v["directory"].as_str().map(str::to_string),
                parent_id: v["parentID"].as_str().map(str::to_string),
            },
        );
    }
    map
}

fn collect_json_files(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_json_files(&path, out, depth - 1);
        } else if path.extension().and_then(|e| e.to_str()) == Some("json") {
            out.push(path);
        }
    }
}
