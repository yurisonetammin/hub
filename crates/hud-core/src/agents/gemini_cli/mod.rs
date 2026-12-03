pub mod parser;

#[cfg(test)]
mod tests;

use crate::agents::common::{file_mtime_ms, is_recently_modified};
use crate::agents::types::{
    AccountQuotaView, FileCursor, QuotaStatus, ScanContext, ScanOutput, TrackerState,
};
use crate::protocol::AgentKind;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Resolves a Gemini CLI `<project-hash>` folder's original workspace path
/// from `.project_root` or `~/.gemini/projects.json`.
fn resolve_project_cwd(
    project_dir: &Path,
    hash_name: &str,
    projects_map: &HashMap<String, String>,
) -> Option<String> {
    let root_file = project_dir.join(".project_root");
    if let Ok(raw) = fs::read_to_string(&root_file) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    projects_map.get(hash_name).cloned()
}

fn load_projects_map(gemini_dir: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let path = gemini_dir.join("projects.json");
    let Ok(raw) = fs::read_to_string(&path) else {
        return map;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return map;
    };
    if let Some(obj) = val.get("projects").and_then(|v| v.as_object()).or_else(|| val.as_object()) {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                // Support both { path: hash } and { hash: path } layouts
                if k.contains('/') || k.contains('\\') {
                    map.insert(s.to_string(), k.clone());
                } else {
                    map.insert(k.clone(), s.to_string());
                }
            }
        }
    }
    map
}

/// Scans a single `<home>/.gemini` directory for chat session JSON files.
pub fn scan_gemini_dir(
    gemini_dir: &Path,
    now_ms: i64,
    within_secs: u64,
    tracker: &mut TrackerState,
) -> ScanOutput {
    let mut out = ScanOutput::default();
    let tmp_dir = gemini_dir.join("tmp");
    if !tmp_dir.is_dir() {
        return out;
    }
    let projects_map = load_projects_map(gemini_dir);
    let Ok(project_entries) = fs::read_dir(&tmp_dir) else {
        return out;
    };

    for proj_entry in project_entries.flatten() {
        let proj_path = proj_entry.path();
        if !proj_path.is_dir() {
            continue;
        }
        let chats_dir = proj_path.join("chats");
        if !chats_dir.is_dir() {
            continue;
        }
        let hash_name = proj_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let cwd = resolve_project_cwd(&proj_path, hash_name, &projects_map);

        let Ok(chat_files) = fs::read_dir(&chats_dir) else {
            continue;
        };
        for file_entry in chat_files.flatten() {
            let path = file_entry.path();
            if !path.is_file()
                || path.extension().and_then(|e| e.to_str()) != Some("json")
                || !is_recently_modified(&path, within_secs)
            {
                continue;
            }
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            let file_size = meta.len();
            let modified_ms = file_mtime_ms(&path);
            if let Some(prev) = tracker.cursors.get(&path) {
                if prev.file_size == file_size && prev.modified_ms == modified_ms {
                    continue;
                }
            }
            if let Some(parsed) = parser::parse_chat_file(
                &path,
                cwd.clone(),
                modified_ms,
                now_ms,
                tracker,
            ) {
                tracker.cursors.insert(
                    path,
                    FileCursor {
                        byte_offset: file_size,
                        line_no: 0,
                        file_size,
                        modified_ms,
                        file_id: None,
                    },
                );
                out.extend(parsed);
            }
        }
    }
    out
}

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for home in &ctx.homes {
        let gemini_dir = home.join(".gemini");
        if gemini_dir.is_dir() {
            out.extend(scan_gemini_dir(&gemini_dir, ctx.now_ms, 30 * 60, tracker));
        }
    }
    out
}

/// Detects configured Gemini CLI credentials (`google_accounts.json` / `oauth_creds.json`
/// / `GEMINI_API_KEY`) to report account status cleanly.
pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let mut out = Vec::new();
    for home in &ctx.homes {
        let gemini_dir = home.join(".gemini");
        let accounts_path = gemini_dir.join("google_accounts.json");
        let oauth_path = gemini_dir.join("oauth_creds.json");

        let active_email = fs::read_to_string(&accounts_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| {
                v["active"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            });
        let has_oauth = oauth_path.is_file();

        if active_email.is_some() || has_oauth {
            let label = active_email.clone().unwrap_or_else(|| "Google OAuth".to_string());
            out.push(AccountQuotaView {
                id: format!("gemini_cli:{label}"),
                agent: AgentKind::GeminiCli,
                provider: "Google".to_string(),
                account_label: Some(label),
                plan: Some("Gemini CLI OAuth".to_string()),
                status: QuotaStatus::Ok,
                windows: Vec::new(),
                balance: None,
                balance_currency: None,
                note: Some("Signed in via Google OAuth".to_string()),
                updated_at_ms: ctx.now_ms, reset_credits: None,
            });
            break;
        }
    }
    out
}
