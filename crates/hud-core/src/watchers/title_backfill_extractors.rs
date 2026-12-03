//! Core agent bounded on-disk title & cwd extractors (Antigravity, Codex,
//! Claude Code, Cursor, WorkBuddy/CodeBuddy) used by `title_backfill`.
use super::title_backfill::project_basename;
use crate::agents::{
    antigravity, claude, codex, common::with_readonly_sqlite, cursor,
    title_clean::sanitize_title, types::ScanContext, workbuddy,
};
use crate::ledger::store::session_meta::SessionMetaWrite;
use crate::protocol::AgentKind;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;

pub(super) const MAX_SCAN_LINES: usize = 160;

pub(super) fn read_head_lines(path: &Path, max_lines: usize) -> Vec<String> {
    if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e == "zst" || e == "zstd") {
        return crate::agents::common::read_zstd_lines(path)
            .map(|v| v.into_iter().take(max_lines).map(|(_, l)| l).collect())
            .unwrap_or_default();
    }
    File::open(path)
        .map(|f| BufReader::new(f).lines().map_while(Result::ok).take(max_lines).collect())
        .unwrap_or_default()
}

pub(super) fn push_write(
    out: &mut Vec<SessionMetaWrite>,
    agent: AgentKind,
    session_id: String,
    title: Option<String>,
    cwd: Option<String>,
    client_surface: Option<String>,
) {
    let title = title.and_then(|t| sanitize_title(&t, 80));
    let cwd = cwd.map(|c| c.trim().to_owned()).filter(|c| !c.is_empty());
    if title.is_none() && cwd.is_none() {
        return;
    }
    let project = cwd.as_deref().and_then(project_basename);
    out.push(SessionMetaWrite { agent, session_id, project, cwd, title, client_surface });
}

pub(super) fn backfill_antigravity(
    ctx: &ScanContext,
    wanted: &HashSet<String>,
    out: &mut Vec<SessionMetaWrite>,
) {
    let mut found = HashSet::new();
    for root in antigravity::gemini_roots(ctx) {
        for surface in antigravity::transcript::SURFACE_DIRS {
            let brain = root.join(surface).join("brain");
            if !brain.is_dir() { continue; }
            for sid in wanted {
                if found.contains(sid) { continue; }
                let conv_dir = brain.join(sid);
                let transcript = conv_dir.join(".system_generated/logs/transcript.jsonl");
                if !transcript.is_file() { continue; }
                let (mut title, mut cwd) = (None, None);
                for line in read_head_lines(&transcript, MAX_SCAN_LINES) {
                    let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                    if cwd.is_none() {
                        cwd = v["cwd"].as_str().or_else(|| v["workspace_path"].as_str())
                            .or_else(|| v["workspacePaths"].as_array()?.first()?.as_str())
                            .map(str::to_owned);
                    }
                    if title.is_none() && v["type"] == "USER_INPUT" && v["source"] != "SYSTEM" {
                        title = v["content"].as_str().and_then(|s| sanitize_title(s, 72));
                    }
                    if title.is_some() && cwd.is_some() { break; }
                }
                if title.is_none() {
                    title = fs::read_to_string(conv_dir.join("task.md")).ok().and_then(|s| {
                        s.lines().find_map(|l| l.trim().strip_prefix('#').map(|h| h.trim_start_matches('#').trim().to_owned()))
                    }).and_then(|h| sanitize_title(&h, 72));
                }
                if title.is_some() || cwd.is_some() {
                    found.insert(sid.clone());
                    let surf = antigravity::transcript::client_from_path(&transcript);
                    push_write(out, AgentKind::Antigravity, sid.clone(), title, cwd, surf);
                }
            }
        }
    }
}

pub(super) fn backfill_codex(
    ctx: &ScanContext,
    wanted: &HashSet<String>,
    out: &mut Vec<SessionMetaWrite>,
) {
    let mut found = HashSet::new();
    for home in codex::providers::discover_codex_homes(ctx) {
        for path in codex::transcript::discover_rollout_files(&home, 90, None) {
            if found.len() >= wanted.len() { return; }
            let stem = codex::transcript::rollout_segment(&path).trim_end_matches(".jsonl");
            let quick = wanted.iter().any(|id| stem == id || stem.ends_with(id));
            let lines = read_head_lines(&path, if quick { MAX_SCAN_LINES } else { 2 });
            let Some(first) = lines.first().and_then(|l| serde_json::from_str::<Value>(l).ok()) else { continue };
            let parsed = codex::transcript::parse_session_meta(&first);
            let sid = parsed.as_ref().and_then(|m| m.session_id.clone()).unwrap_or_else(|| stem.to_owned());
            if !wanted.contains(&sid) || !found.insert(sid.clone()) { continue; }
            let full = if quick { lines } else { read_head_lines(&path, MAX_SCAN_LINES) };
            let mut cwd = parsed.as_ref().and_then(|m| m.cwd.clone());
            let surface = parsed.as_ref().and_then(|m| m.client_surface.clone());
            let mut title = None;
            for line in &full {
                let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
                if cwd.is_none() { cwd = v["payload"]["cwd"].as_str().map(str::to_owned); }
                if title.is_none() { title = codex::transcript::extract_user_prompt(&v); }
                if title.is_some() && cwd.is_some() { break; }
            }
            push_write(out, AgentKind::Codex, sid, title, cwd, surface);
        }
    }
}

pub(super) fn backfill_claude(
    ctx: &ScanContext,
    wanted: &HashSet<String>,
    out: &mut Vec<SessionMetaWrite>,
) {
    let mut found = HashSet::new();
    for (config_dir, _) in claude::discover_config_dirs(ctx) {
        let Ok(proj_dirs) = fs::read_dir(config_dir.join("projects")) else { continue };
        for proj in proj_dirs.flatten() {
            let dir = proj.path();
            if !dir.is_dir() { continue; }
            for sid in wanted {
                if found.contains(sid) || sid.contains(":sub:") { continue; }
                let path = dir.join(format!("{sid}.jsonl"));
                if !path.is_file() { continue; }
                let (mut title, mut prio, mut cwd, mut surface) = (None, 3u8, None, None);
                for line in read_head_lines(&path, MAX_SCAN_LINES * 2) {
                    let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                    if cwd.is_none() { cwd = v["cwd"].as_str().filter(|s| !s.is_empty()).map(str::to_owned); }
                    if surface.is_none() {
                        surface = claude::registry_file::entrypoint_to_surface(v["entrypoint"].as_str(), None);
                    }
                    match v["type"].as_str().unwrap_or("") {
                        "custom-title" => {
                            if let Some(t) = v["customTitle"].as_str().and_then(|s| sanitize_title(s, 80)) {
                                title = Some(t); prio = 0;
                            }
                        }
                        "ai-title" if prio >= 1 => {
                            if let Some(t) = v["aiTitle"].as_str().and_then(|s| sanitize_title(s, 80)) {
                                title = Some(t); prio = 1;
                            }
                        }
                        "user" if prio >= 2 && claude::transcript::is_claude_prompt(&v) => {
                            let c = &v["message"]["content"];
                            let raw = c.as_str().or_else(|| {
                                c.as_array()?.iter().find(|p| p["type"] == "text").and_then(|p| p["text"].as_str())
                            });
                            if let Some(t) = raw.and_then(|s| sanitize_title(s, 80)) {
                                title = Some(t); prio = 2;
                            }
                        }
                        _ => {}
                    }
                }
                if title.is_some() || cwd.is_some() {
                    found.insert(sid.clone());
                    push_write(out, AgentKind::ClaudeCode, sid.clone(), title, cwd, surface);
                }
            }
        }
    }
}

pub(super) fn backfill_cursor(
    ctx: &ScanContext,
    wanted: &HashSet<String>,
    out: &mut Vec<SessionMetaWrite>,
) {
    let mut found = HashSet::new();
    for db_path in cursor::discover_state_dbs(ctx) {
        let Ok(rows) = with_readonly_sqlite(&db_path, |conn| {
            Ok(cursor::sessions::read_sessions_from_conn(conn, ctx.now_ms))
        }) else { continue };
        for (raw_id, _, delta) in rows {
            let sid = if wanted.contains(&delta.session_id) { delta.session_id }
                else if wanted.contains(&raw_id) { raw_id } else { continue };
            if found.insert(sid.clone()) {
                push_write(out, AgentKind::Cursor, sid, delta.title_hint, delta.cwd, delta.client_surface);
            }
        }
    }
}

pub(super) fn backfill_workbuddy(
    ctx: &ScanContext,
    agent: AgentKind,
    wanted: &HashSet<String>,
    out: &mut Vec<SessionMetaWrite>,
) {
    let prefix = format!("{}:", agent.cli_arg());
    let mut found = HashSet::new();
    for (root_agent, root) in workbuddy::project_roots(ctx) {
        if root_agent != agent { continue; }
        let Ok(projs) = fs::read_dir(&root) else { continue };
        for proj in projs.flatten() {
            let dir = proj.path();
            if !dir.is_dir() { continue; }
            for sid in wanted {
                if found.contains(sid) { continue; }
                let path = dir.join(format!("{}.jsonl", sid.strip_prefix(&prefix).unwrap_or(sid)));
                if !path.is_file() { continue; }
                let (mut title, mut rank, mut cwd, mut surface) = (None, u8::MAX, None, None);
                for line in read_head_lines(&path, MAX_SCAN_LINES) {
                    let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                    if cwd.is_none() { cwd = workbuddy::items::non_empty(&v["cwd"]).map(str::to_owned); }
                    if surface.is_none() { surface = workbuddy::items::detect_client_surface(&v); }
                    for (r, k, f) in [(0u8, "custom-title", "customTitle"), (1, "ai-title", "aiTitle"), (2, "topic", "topic")] {
                        if v["type"] == k && r <= rank {
                            if let Some(t) = workbuddy::items::non_empty(&v[f]).and_then(workbuddy::items::clean_title) {
                                title = Some(t); rank = r;
                            }
                        }
                    }
                    if rank > 3 {
                        if let workbuddy::items::BuddyLineItem::UserPrompt { text, is_prompt: true } = workbuddy::items::interpret_line(&v) {
                            if let Some(t) = workbuddy::items::clean_title(&text) { title = Some(t); rank = 3; }
                        }
                    }
                }
                if title.is_some() || cwd.is_some() {
                    found.insert(sid.clone());
                    push_write(out, agent, sid.clone(), title, cwd, surface);
                }
            }
        }
    }
}
