//! Local Antigravity language server discovery & loopback RPC client
//! (`GetUserStatus` + `RetrieveUserQuotaSummary`).
use super::gemini_roots;
use super::os_probe::ProcessInfo;
use super::transcript::SURFACE_DIRS;
use crate::agents::types::ScanContext;
use reqwest::blocking::Client;
use reqwest::header::HeaderValue;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MAX_DAEMON_JSON_BYTES: u64 = 4096;
const DISCOVERY_BUDGET: Duration = Duration::from_secs(6);

mod messaging;
pub use messaging::{local_model_status, send_local_message, start_local_conversation, LocalMessageError};

/// Metadata saved by Antigravity 2.34+ under `<gemini>/<surface>/daemon/*.json`.
#[derive(Debug, Clone)]
pub struct SavedDaemonInfo {
    pub pid: u32,
    pub csrf_token: String,
    pub https_port: Option<u16>,
    pub http_port: Option<u16>,
}

/// Candidate language-server RPC endpoint discovered from processes or daemon files.
#[derive(Debug, Clone)]
pub struct ServiceCandidate {
    pub pid: u32,
    pub scheme: &'static str,
    pub port: u16,
    pub csrf_token: String,
    pub scope: String,
}

/// Raw Tier-1 RPC reading from one running Antigravity language server.
#[derive(Debug, Clone)]
pub struct ServiceReading {
    pub scope: String,
    pub status: Value,
    pub summary: Option<Value>,
}

/// Extracts `--flag value` or `--flag=value` from a process command line.
pub fn parse_cli_flag(command: &str, name: &str) -> Option<String> {
    let target = format!("--{name}");
    let mut offset = 0;
    while let Some(found) = command[offset..].find(&target) {
        let at = offset + found;
        let after = at + target.len();
        let before_ok = at == 0 || command.as_bytes()[at - 1].is_ascii_whitespace();
        let after_ok = command
            .as_bytes()
            .get(after)
            .is_some_and(|b| *b == b'=' || b.is_ascii_whitespace());
        if before_ok && after_ok {
            let value = command[after..].trim_start_matches('=').trim_start();
            let value = if let Some(quote @ ('\'' | '"')) = value.chars().next() {
                value[1..].split(quote).next()?
            } else {
                value.split_whitespace().next()?
            };
            if !value.is_empty() && !value.bytes().any(|b| matches!(b, 0 | b'\r' | b'\n')) {
                return Some(value.to_owned());
            }
        }
        offset = after;
    }
    None
}

/// Loads saved daemon JSON metadata (`pid`, `csrfToken`, `httpsPort`, `httpPort`).
pub fn load_saved_daemons(ctx: &ScanContext) -> HashMap<u32, SavedDaemonInfo> {
    let mut map = HashMap::new();
    for root in gemini_roots(ctx) {
        for surface in SURFACE_DIRS {
            let Ok(entries) = std::fs::read_dir(root.join(surface).join("daemon")) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|e| e != "json") {
                    continue;
                }
                let Ok(meta) = entry.metadata() else { continue };
                if !meta.is_file() || meta.len() > MAX_DAEMON_JSON_BYTES {
                    continue;
                }
                let Some(val) = std::fs::read(&path)
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                else {
                    continue;
                };
                if let Some(info) = parse_daemon_json(&val) {
                    map.insert(info.pid, info);
                }
            }
        }
    }
    map
}

pub(crate) fn parse_daemon_json(val: &Value) -> Option<SavedDaemonInfo> {
    let pid = val["pid"].as_u64().and_then(|p| u32::try_from(p).ok())?;
    let token = val["csrfToken"]
        .as_str()
        .or_else(|| val["csrf_token"].as_str())
        .filter(|t| !t.is_empty() && !t.bytes().any(|b| b.is_ascii_control()))?;
    let https_port = val["httpsPort"]
        .as_u64()
        .or_else(|| val["https_port"].as_u64())
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p != 0);
    let http_port = val["httpPort"]
        .as_u64()
        .or_else(|| val["http_port"].as_u64())
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p != 0);
    Some(SavedDaemonInfo {
        pid,
        csrf_token: token.to_owned(),
        https_port,
        http_port,
    })
}

pub(crate) fn build_service_candidates(
    processes: &[ProcessInfo],
    saved: &HashMap<u32, SavedDaemonInfo>,
    ports_for_pid: impl Fn(u32) -> Vec<u16>,
) -> Vec<ServiceCandidate> {
    let mut candidates = Vec::new();
    for proc_info in processes {
        let token = parse_cli_flag(&proc_info.command, "csrf_token")
            .or_else(|| saved.get(&proc_info.pid).map(|d| d.csrf_token.clone()))
            .unwrap_or_default();
        let mut ports = ports_for_pid(proc_info.pid);
        if let Some(info) = saved.get(&proc_info.pid) {
            if let Some(p) = info.https_port.filter(|p| !ports.contains(p)) {
                ports.insert(0, p);
            }
            if let Some(p) = info.http_port.filter(|_| !token.is_empty()) {
                candidates.push(ServiceCandidate {
                    pid: proc_info.pid,
                    scheme: "http",
                    port: p,
                    csrf_token: token.clone(),
                    scope: format!("pid:{}:http:{p}", proc_info.pid),
                });
            }
        }
        if !token.is_empty() {
            for port in ports {
                candidates.push(ServiceCandidate {
                    pid: proc_info.pid,
                    scheme: "https",
                    port,
                    csrf_token: token.clone(),
                    scope: format!("pid:{}:https:{port}", proc_info.pid),
                });
            }
        }
        if let Some(ext_port) = parse_cli_flag(&proc_info.command, "extension_server_port")
            .and_then(|v| v.parse::<u16>().ok())
            .filter(|p| *p != 0)
        {
            let ext_token = parse_cli_flag(&proc_info.command, "extension_server_csrf_token")
                .unwrap_or_else(|| token.clone());
            if !ext_token.is_empty() {
                candidates.push(ServiceCandidate {
                    pid: proc_info.pid,
                    scheme: "http",
                    port: ext_port,
                    csrf_token: ext_token,
                    scope: format!("pid:{}:ext:{ext_port}", proc_info.pid),
                });
            }
        }
    }
    candidates
}

pub(crate) fn query_service_candidates(candidates: &[ServiceCandidate]) -> Vec<ServiceReading> {
    if candidates.is_empty() {
        return Vec::new();
    }
    let Ok(client) = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .danger_accept_invalid_certs(true)
        .connect_timeout(Duration::from_secs(1))
        .timeout(Duration::from_secs(2))
        .build()
    else {
        return Vec::new();
    };

    let handshake = json!({
        "metadata": {
            "ideName": "antigravity",
            "extensionName": "antigravity",
            "locale": "en",
            "ideVersion": "unknown"
        }
    });
    let deadline = Instant::now() + DISCOVERY_BUDGET;
    let mut answered_pids = HashSet::new();
    let mut readings = Vec::new();

    for cand in candidates {
        if Instant::now() >= deadline || answered_pids.contains(&cand.pid) {
            continue;
        }
        let Ok(status) = rpc_post(&client, cand, "GetUserStatus", &handshake) else {
            continue;
        };
        if !status["userStatus"].is_object() {
            continue;
        }
        answered_pids.insert(cand.pid);
        let summary = rpc_post(
            &client,
            cand,
            "RetrieveUserQuotaSummary",
            &json!({ "forceRefresh": false }),
        )
        .ok();
        readings.push(ServiceReading {
            scope: cand.scope.clone(),
            status,
            summary,
        });
    }
    readings
}

fn rpc_post(
    client: &Client,
    cand: &ServiceCandidate,
    method: &str,
    params: &Value,
) -> Result<Value, String> {
    let mut csrf = HeaderValue::from_str(&cand.csrf_token).map_err(|e| e.to_string())?;
    csrf.set_sensitive(true);
    let url = format!(
        "{}://127.0.0.1:{}/exa.language_server_pb.LanguageServerService/{method}",
        cand.scheme, cand.port
    );
    let resp = client
        .post(url)
        .header("Connect-Protocol-Version", "1")
        .header("X-Codeium-Csrf-Token", csrf)
        .json(params)
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.json::<Value>().map_err(|e| e.to_string())
}

pub(crate) fn running_cli_executable(processes: &[ProcessInfo]) -> Option<String> {
    processes.iter().find_map(|p| {
        let name = PathBuf::from(&p.executable)
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_ascii_lowercase)?;
        matches!(name.as_str(), "agy" | "agy.exe").then(|| p.executable.clone())
    })
}
