use crate::protocol::SessionStatus;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Live process status reported by Claude Code in `sessions/<pid>.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LiveProcessStatus {
    Idle,
    Busy,
    Waiting,
}

impl LiveProcessStatus {
    pub fn to_session_status(self) -> SessionStatus {
        match self {
            LiveProcessStatus::Waiting => SessionStatus::WaitingInput,
            LiveProcessStatus::Busy => SessionStatus::Running,
            LiveProcessStatus::Idle => SessionStatus::Idle,
        }
    }
}

/// Parsed Claude Code process registry entry (`<config_dir>/sessions/<pid>.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryEntry {
    pub pid: Option<u32>,
    pub session_id: String,
    pub cwd: Option<String>,
    pub kind: Option<String>,
    pub entrypoint: Option<String>,
    pub status: Option<LiveProcessStatus>,
    pub pid_domain: Option<String>,
    pub started_unix_secs: Option<i64>,
    pub version: Option<String>,
}

impl RegistryEntry {
    pub fn client_surface(&self) -> Option<String> {
        entrypoint_to_surface(self.entrypoint.as_deref(), self.kind.as_deref())
    }
}

/// Maps Claude Code's `entrypoint` / `kind` fields to a clean HUD surface pill.
pub fn entrypoint_to_surface(entrypoint: Option<&str>, kind: Option<&str>) -> Option<String> {
    let ep = entrypoint.map(str::trim).filter(|s| !s.is_empty());
    match ep {
        Some(s) if s.contains("desktop") => Some("Desktop".to_string()),
        Some(s) if s.contains("vscode") || s.contains("cursor") || s.contains("ide") || s.contains("jetbrains") => {
            Some("IDE".to_string())
        }
        Some("cli") | Some("sdk-cli") | Some("claude-cli") => Some("CLI".to_string()),
        Some("sdk") | Some("sdk-ts") | Some("sdk-py") => Some("SDK".to_string()),
        Some(other) => Some(other.to_string()),
        None => match kind.map(str::trim) {
            Some("desktop") => Some("Desktop".to_string()),
            Some("ide") => Some("IDE".to_string()),
            Some("cli") => Some("CLI".to_string()),
            _ => None,
        },
    }
}

pub fn is_valid_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(idx, b)| {
            if [8, 13, 18, 23].contains(&idx) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

/// Parses one `sessions/<pid>.json` JSON document.
pub fn parse_registry_value(value: &Value, fallback_pid: Option<u32>) -> Option<RegistryEntry> {
    let text = |key: &str| {
        value
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let session_id = text("sessionId").filter(|id| is_valid_uuid(id) || id.len() >= 8)?;
    let pid = value
        .get("pid")
        .and_then(|v| v.as_u64())
        .and_then(|p| u32::try_from(p).ok())
        .or(fallback_pid);
    let status = match value.get("status").and_then(|v| v.as_str()) {
        Some("waiting") => Some(LiveProcessStatus::Waiting),
        Some("busy") => Some(LiveProcessStatus::Busy),
        Some("idle") => Some(LiveProcessStatus::Idle),
        _ => None,
    };
    let started_unix_secs = value.get("procStart").and_then(|v| v.as_str()).and_then(|s| {
        chrono::NaiveDateTime::parse_from_str(s.trim(), "%a %b %e %H:%M:%S %Y")
            .ok()
            .map(|dt| dt.and_utc().timestamp())
    });

    Some(RegistryEntry {
        pid,
        session_id,
        cwd: text("cwd"),
        kind: text("kind"),
        entrypoint: text("entrypoint"),
        status,
        pid_domain: text("pidDomain"),
        started_unix_secs,
        version: text("version"),
    })
}

/// Scans `<config_dir>/sessions/*.json` and returns a map keyed by `session_id`.
/// If multiple processes reference the same session, keeps the most pressing status
/// (`Waiting > Busy > Idle`).
pub fn scan_registry(config_dir: &Path) -> HashMap<String, RegistryEntry> {
    let sessions_dir = config_dir.join("sessions");
    let Ok(entries) = fs::read_dir(&sessions_dir) else {
        return HashMap::new();
    };

    let mut out: HashMap<String, RegistryEntry> = HashMap::new();
    for dir_entry in entries.flatten() {
        let path = dir_entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > 256 * 1024 {
            continue;
        }
        let fallback_pid = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<u32>().ok());
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        let Some(entry) = parse_registry_value(&val, fallback_pid) else {
            continue;
        };

        out.entry(entry.session_id.clone())
            .and_modify(|existing| {
                if entry.status > existing.status {
                    existing.status = entry.status;
                }
                if existing.pid.is_none() {
                    existing.pid = entry.pid;
                }
                if existing.cwd.is_none() {
                    existing.cwd = entry.cwd.clone();
                }
                if existing.entrypoint.is_none() {
                    existing.entrypoint = entry.entrypoint.clone();
                }
            })
            .or_insert(entry);
    }
    out
}
