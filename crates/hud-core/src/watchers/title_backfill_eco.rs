//! On-disk title & cwd extractors for OpenCode family, Gemini CLI, and eco agents
//! (DeepSeek, Pi/OhMyPi, ZCode, Grok CLI, Copilot).
use super::title_backfill_extractors::{push_write, read_head_lines, MAX_SCAN_LINES};
use crate::agents::{common::with_readonly_sqlite, opencode, title_clean::sanitize_title, types::ScanContext};
use crate::ledger::store::session_meta::SessionMetaWrite;
use crate::protocol::AgentKind;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

const MAX_JSON_BYTES: u64 = 16 * 1024 * 1024;

pub(super) fn backfill_opencode(
    ctx: &ScanContext,
    agent: AgentKind,
    wanted: &HashSet<String>,
    out: &mut Vec<SessionMetaWrite>,
) {
    let Some(store) = opencode::ALL_STORES.iter().find(|s| s.kind == agent) else { return };
    let mut found = HashSet::new();
    for dir in opencode::discover_store_dirs(ctx, store) {
        let db = dir.join(store.database);
        if !db.is_file() { continue; }
        let Ok(hits) = with_readonly_sqlite(&db, |conn| {
            let mut found_rows = Vec::new();
            let Ok(mut stmt) = conn.prepare("SELECT id, title, directory FROM session") else { return Ok(found_rows) };
            if let Ok(mut rows) = stmt.query([]) {
                while let Ok(Some(r)) = rows.next() {
                    let Ok(id) = r.get::<_, String>(0) else { continue };
                    let pref = format!("{}:{id}", store.id_prefix);
                    let sid = if wanted.contains(&pref) { pref } else if wanted.contains(&id) { id } else { continue };
                    let title = r.get::<_, Option<String>>(1).ok().flatten().filter(|t| {
                        !((t.starts_with("New session - ") || t.starts_with("Child session - ")) && t.ends_with('Z'))
                    });
                    found_rows.push((sid, title, r.get::<_, Option<String>>(2).ok().flatten()));
                }
            }
            Ok(found_rows)
        }) else { continue };
        for (sid, title, cwd) in hits {
            if found.insert(sid.clone()) {
                push_write(out, agent, sid, title, cwd, Some("CLI".into()));
            }
        }
    }
}

pub(super) fn backfill_gemini_cli(
    ctx: &ScanContext,
    wanted: &HashSet<String>,
    out: &mut Vec<SessionMetaWrite>,
) {
    let mut found = HashSet::new();
    for home in &ctx.homes {
        let Ok(projs) = fs::read_dir(home.join(".gemini/tmp")) else { continue };
        for proj in projs.flatten() {
            let pdir = proj.path();
            let cwd = fs::read_to_string(pdir.join(".project_root")).ok()
                .map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
            let Ok(chats) = fs::read_dir(pdir.join("chats")) else { continue };
            for file in chats.flatten() {
                let p = file.path();
                if p.extension().and_then(|e| e.to_str()) != Some("json")
                    || fs::metadata(&p).is_ok_and(|m| m.len() > MAX_JSON_BYTES)
                {
                    continue;
                }
                let Some(v) = fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()) else { continue };
                let raw_id = v["sessionId"].as_str().unwrap_or_default();
                let pref = format!("gemini:{raw_id}");
                let sid = if wanted.contains(&pref) { pref } else if wanted.contains(raw_id) { raw_id.to_owned() } else { continue };
                if !found.insert(sid.clone()) { continue; }
                let title = v["summary"].as_str().and_then(|s| sanitize_title(s, 80)).or_else(|| {
                    v["messages"].as_array()?.iter()
                        .find(|m| m["type"] == "user" || m["role"] == "user")
                        .and_then(|m| {
                            m["content"].as_str()
                                .or_else(|| m["content"].as_array()?.iter().find_map(|x| x.as_str().or_else(|| x["text"].as_str())))
                                .and_then(|s| sanitize_title(s, 80))
                        })
                });
                push_write(out, AgentKind::GeminiCli, sid, title, cwd.clone(), Some("CLI".into()));
            }
        }
    }
}

pub(super) fn backfill_deepseek(
    ctx: &ScanContext,
    wanted: &HashSet<String>,
    out: &mut Vec<SessionMetaWrite>,
) {
    for home in &ctx.homes {
        let Ok(entries) = fs::read_dir(home.join(".dsh/sessions")) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("jsonl") { continue; }
            let mut sid = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_owned();
            let (mut cwd, mut title) = (None, None);
            for line in read_head_lines(&p, MAX_SCAN_LINES) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                match v["type"].as_str().unwrap_or("") {
                    "session" => {
                        if let Some(id) = v["id"].as_str().filter(|s| !s.is_empty()) { sid = id.to_owned(); }
                        if let Some(c) = v["cwd"].as_str() { cwd = Some(c.to_owned()); }
                    }
                    "session/title" => { if let Some(t) = v["data"]["title"].as_str() { title = Some(t.to_owned()); } }
                    "user/message" if title.is_none() => {
                        if let Some(t) = v["data"]["content"].as_str() { title = Some(t.to_owned()); }
                    }
                    _ => {}
                }
            }
            if wanted.contains(&sid) { push_write(out, AgentKind::DeepSeek, sid, title, cwd, Some("CLI".into())); }
        }
    }
}

pub(super) fn backfill_pi(
    ctx: &ScanContext,
    agent: AgentKind,
    wanted: &HashSet<String>,
    out: &mut Vec<SessionMetaWrite>,
) {
    let sub = if agent == AgentKind::OhMyPi { ".omp/agent/sessions" } else { ".pi/agent/sessions" };
    let prefix = format!("{}:", agent.cli_arg());
    let mut stack: Vec<PathBuf> = ctx.homes.iter().map(|h| h.join(sub)).filter(|p| p.is_dir()).collect();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() { stack.push(p); continue; }
            if p.extension().and_then(|x| x.to_str()) != Some("jsonl") { continue; }
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let (mut sid, mut cwd, mut title) = (format!("{prefix}{stem}"), None, None);
            for line in read_head_lines(&p, MAX_SCAN_LINES) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                match v["type"].as_str().unwrap_or("") {
                    "session" => {
                        if let Some(id) = v["id"].as_str().filter(|s| !s.is_empty()) { sid = format!("{prefix}{id}"); }
                        if let Some(c) = v["cwd"].as_str() { cwd = Some(c.to_owned()); }
                        if let Some(t) = v["title"].as_str() { title = Some(t.to_owned()); }
                    }
                    "session_info" => { if let Some(t) = v["name"].as_str() { title = Some(t.to_owned()); } }
                    "title_change" => { if let Some(t) = v["title"].as_str() { title = Some(t.to_owned()); } }
                    "message" if title.is_none() && v["message"]["role"] == "user" => {
                        let c = &v["message"]["content"];
                        if let Some(t) = c.as_str().or_else(|| c.as_array()?.iter().find(|x| x["type"] == "text").and_then(|x| x["text"].as_str())) {
                            title = Some(t.to_owned());
                        }
                    }
                    _ => {}
                }
            }
            if wanted.contains(&sid) { push_write(out, agent, sid, title, cwd, Some("CLI".into())); }
        }
    }
}

pub(super) fn backfill_zcode(ctx: &ScanContext, wanted: &HashSet<String>, out: &mut Vec<SessionMetaWrite>) {
    for home in &ctx.homes {
        let db = home.join(".zcode/cli/db/db.sqlite");
        if !db.is_file() { continue; }
        let Ok(hits) = with_readonly_sqlite(&db, |conn| {
            let mut found_rows = Vec::new();
            let Ok(mut stmt) = conn.prepare("SELECT id, title, cwd FROM sessions") else { return Ok(found_rows) };
            if let Ok(mut rows) = stmt.query([]) {
                while let Ok(Some(r)) = rows.next() {
                    let Ok(id) = r.get::<_, String>(0) else { continue };
                    if wanted.contains(&id) {
                        found_rows.push((id, r.get::<_, Option<String>>(1).ok().flatten(), r.get::<_, Option<String>>(2).ok().flatten()));
                    }
                }
            }
            Ok(found_rows)
        }) else { continue };
        for (id, title, cwd) in hits {
            push_write(out, AgentKind::ZCode, id, title, cwd, Some("CLI".into()));
        }
    }
}

pub(super) fn backfill_grok_cli(ctx: &ScanContext, wanted: &HashSet<String>, out: &mut Vec<SessionMetaWrite>) {
    for home in &ctx.homes {
        for sid in wanted {
            let p = home.join(".grok/sessions").join(sid.strip_prefix("grok:").unwrap_or(sid)).join("updates.jsonl");
            if !p.is_file() { continue; }
            let (mut cwd, mut title) = (None, None);
            for line in read_head_lines(&p, MAX_SCAN_LINES) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                if cwd.is_none() { cwd = v["params"]["_meta"]["cwd"].as_str().map(str::to_owned); }
                if title.is_none() && v["params"]["update"]["sessionUpdate"] == "user_message_chunk" {
                    title = v["params"]["update"]["content"]["text"].as_str()
                        .or_else(|| v["params"]["update"]["text"].as_str()).map(str::to_owned);
                }
                if title.is_some() && cwd.is_some() { break; }
            }
            push_write(out, AgentKind::GrokCli, sid.clone(), title, cwd, Some("CLI".into()));
        }
    }
}

pub(super) fn backfill_copilot(ctx: &ScanContext, wanted: &HashSet<String>, out: &mut Vec<SessionMetaWrite>) {
    for home in &ctx.homes {
        for sid in wanted {
            let p = home.join(".copilot/session-state").join(sid.strip_prefix("copilot:").unwrap_or(sid)).join("events.jsonl");
            if !p.is_file() { continue; }
            let (mut cwd, mut title) = (None, None);
            for line in read_head_lines(&p, MAX_SCAN_LINES) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                let d = &v["data"];
                if v["type"] == "session.start" && cwd.is_none() {
                    cwd = d["context"]["cwd"].as_str().map(str::to_owned);
                } else if v["type"] == "user.message" && title.is_none() {
                    title = d["content"].as_str().or_else(|| d["text"].as_str()).or_else(|| d["message"].as_str()).map(str::to_owned);
                }
                if title.is_some() && cwd.is_some() { break; }
            }
            push_write(out, AgentKind::Copilot, sid.clone(), title, cwd, Some("CLI".into()));
        }
    }
}
