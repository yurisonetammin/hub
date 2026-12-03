use crate::agents::common::{
    is_recently_modified, make_event_key, project_from_cwd, read_jsonl_incremental,
};
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext, ScanOutput, SessionDelta,
    TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const ACCOUNT_KEY: &str = "sand.client.slice.client-meta.account-slot";
const PREFIX: &str = "sand.client.slice.account.";

fn base32(bytes: &[u8]) -> String {
    const A: &[u8] = b"abcdefghijklmnopqrstuvwxyz234567";
    let (mut bits, mut buf, mut s) = (0u32, 0u32, String::new());
    for b in bytes {
        buf = (buf << 8) | u32::from(*b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            s.push(A[((buf >> bits) & 31) as usize] as char);
        }
        buf &= (1 << bits) - 1;
    }
    if bits > 0 {
        s.push(A[((buf << (5 - bits)) & 31) as usize] as char);
    }
    s
}

fn pct_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn cache_blob_path(dir: &Path, key: &str) -> PathBuf {
    let name = format!("{}.blob", base32(key.as_bytes()));
    if name.len() <= 240 {
        dir.join(name)
    } else {
        dir.join(format!("{}.kblob", base32(&Sha256::digest(key.as_bytes()))))
    }
}

fn read_cache_entry(dir: &Path, key: &str, schema: u64) -> Option<Value> {
    let file = cache_blob_path(dir, key);
    let meta = fs::symlink_metadata(&file).ok()?;
    if meta.file_type().is_symlink() || meta.len() > 16 * 1024 * 1024 {
        return None;
    }
    let raw = fs::read(&file).ok()?;
    let payload = if raw.first() == Some(&b'"') {
        let nl = raw.iter().position(|b| *b == b'\n')?;
        if serde_json::from_slice::<String>(&raw[..nl]).ok()? != key {
            return None;
        }
        &raw[nl + 1..]
    } else {
        &raw
    };
    let v: Value = serde_json::from_slice(payload).ok()?;
    (v["schemaVersion"] == schema).then(|| v.get("value").cloned()).flatten()
}

fn grok_cli_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    std::env::var_os("GROK_HOME")
        .into_iter()
        .map(PathBuf::from)
        .chain(ctx.homes.iter().map(|h| h.join(".grok")))
        .filter(|p| p.is_dir() && seen.insert(p.clone()))
        .collect()
}

fn grok_bot_cache_dir(ctx: &ScanContext) -> Option<PathBuf> {
    if let Some(appdata) = &ctx.appdata {
        let p = appdata.join("Grok Bot").join("sand-client-persistence");
        if p.is_dir() {
            return Some(p);
        }
    }
    ctx.homes.iter().find_map(|h| {
        let p = h.join("Library").join("Application Support").join("Grok Bot").join("sand-client-persistence");
        p.is_dir().then_some(p)
    })
}

/// Scans Grok CLI (`~/.grok/sessions/**/updates.jsonl`) and Grok Bot desktop cache.
pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for root in grok_cli_roots(ctx) {
        let Ok(entries) = fs::read_dir(root.join("sessions")) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            let updates = p.join("updates.jsonl");
            if !p.is_dir() || !updates.is_file() || !is_recently_modified(&updates, 30 * 60) {
                continue;
            }
            let stem = p.file_name().and_then(|s| s.to_str()).unwrap_or("grok");
            let lines = read_jsonl_incremental(&updates, tracker);
            if !lines.is_empty() {
                parse_grok_updates(&lines, stem, tracker, &mut out);
            }
        }
    }
    if let Some(bot_dir) = grok_bot_cache_dir(ctx) {
        scan_grok_bot_cache(&bot_dir, ctx.now_ms, tracker, &mut out);
    }
    out
}

/// Parses Grok CLI `updates.jsonl` session/turn/usage lines.
pub fn parse_grok_updates(
    lines: &[(u64, String)],
    file_stem: &str,
    tracker: &mut TrackerState,
    out: &mut ScanOutput,
) {
    let mut session_id = format!("grok:{file_stem}");
    let mut model = tracker.session_meta.get(&session_id).and_then(|m| m.model.clone());
    let mut cwd = tracker.session_meta.get(&session_id).and_then(|m| m.cwd.clone());
    let mut title = tracker.session_meta.get(&session_id).and_then(|m| m.title.clone());
    let mut status = SessionStatus::Running;
    let mut activity = "Grok CLI 会话活动中".to_string();
    let mut latest_ms = 0i64;

    for (line_no, raw) in lines {
        let Ok(v) = serde_json::from_str::<Value>(raw) else { continue };
        if !matches!(v["method"].as_str(), Some("session/update" | "_x.ai/session/update")) {
            continue;
        }
        let p = &v["params"];
        let Some(raw_sid) = p["sessionId"].as_str().filter(|s| !s.is_empty()) else { continue };
        session_id = format!("grok:{raw_sid}");
        let meta = &p["_meta"];
        let at_ms = meta["agentTimestampMs"].as_i64().unwrap_or(0);
        if at_ms > 0 {
            latest_ms = latest_ms.max(at_ms);
        }
        let u = &p["update"];
        if let Some(m) = u["_meta"]["modelId"].as_str().or_else(|| meta["modelId"].as_str()).filter(|s| !s.is_empty()) {
            model = Some(m.to_string());
        }
        if let Some(c) = meta["cwd"].as_str().filter(|s| !s.is_empty()) {
            cwd = Some(c.to_string());
        }
        match u["sessionUpdate"].as_str().unwrap_or("") {
            "user_message_chunk" => {
                if title.is_none() {
                    title = u["content"]["text"].as_str().or_else(|| u["text"].as_str()).and_then(|s| crate::agents::title_clean::sanitize_title(s, 80));
                }
                status = SessionStatus::Running;
                activity = "Grok CLI 正在生成响应".to_string();
            }
            "turn_completed" => {
                status = match u["stop_reason"].as_str() {
                    Some("cancelled") => SessionStatus::Idle,
                    Some("error") => SessionStatus::Error,
                    _ => SessionStatus::Done,
                };
                activity = "Grok CLI 回合已完成".to_string();
                let usage = &u["usage"];
                if usage.is_object() {
                    let raw_in = usage["inputTokens"].as_u64().unwrap_or(0);
                    let out_tok = usage["outputTokens"].as_u64().unwrap_or(0);
                    let read = usage["cachedReadTokens"].as_u64().or_else(|| usage["cacheReadTokens"].as_u64()).unwrap_or(0);
                    if raw_in >= read && raw_in + out_tok > 0 {
                        let used_model = usage["modelUsage"].as_object().filter(|o| o.len() == 1)
                            .and_then(|o| o.keys().next().cloned())
                            .or_else(|| model.clone())
                            .unwrap_or_else(|| "grok-3".to_string());
                        let ev_id = meta["eventId"].as_str().filter(|s| !s.is_empty());
                        let event_key = make_event_key(AgentKind::GrokCli, &session_id, ev_id, file_stem, *line_no);
                        if tracker.seen_ids.insert(event_key.clone()) {
                            out.usages.push(UsageDelta { tools: Vec::new(),
                                event_key,
                                timestamp_ms: at_ms,
                                agent: AgentKind::GrokCli,
                                session_id: session_id.clone(),
                                project: project_from_cwd(AgentKind::GrokCli, cwd.as_deref()),
                                model: used_model,
                                input_tokens: raw_in - read,
                                output_tokens: out_tok,
                                reasoning_tokens: usage["reasoningTokens"].as_u64().unwrap_or(0),
                                cache_read_tokens: read,
                                cache_write_tokens: 0,
                                model_provider: Some("xai".to_string()),
                                is_local_free: false,
                                duration_ms: None,
                                context_window: None,
                                compacted: false,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if latest_ms > 0 {
        let meta = tracker.session_meta.entry(session_id.clone()).or_default();
        meta.model = model.clone();
        meta.cwd = cwd.clone();
        meta.title = title.clone();
        let mut delta = SessionDelta::new(AgentKind::GrokCli, session_id, status, activity, latest_ms);
        delta.model = model; delta.cwd = cwd; delta.title_hint = title;
        delta.client_surface = Some("CLI".to_string());
        out.sessions.push(delta);
    }
}

fn scan_grok_bot_cache(dir: &Path, now_ms: i64, tracker: &mut TrackerState, out: &mut ScanOutput) {
    let Some(slot) = read_cache_entry(dir, ACCOUNT_KEY, 1)
        .and_then(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_string))
    else {
        return;
    };
    let rkey = format!("{PREFIX}{}.roster.last-roster", pct_encode(&slot));
    let Some(roster) = read_cache_entry(dir, &rkey, 1).or_else(|| read_cache_entry(dir, &rkey, 2)) else {
        return;
    };
    let agents = roster["agents"].as_array().or_else(|| roster.as_array()).map(Vec::as_slice).unwrap_or(&[]);
    let slot_hash = format!("{:x}", Sha256::digest(slot.as_bytes()))[..12].to_string();
    for item in agents {
        let Some(agent_id) = item["id"].as_str().filter(|s| !s.is_empty()) else { continue };
        let sid = format!("grok-bot:{slot_hash}:{agent_id}");
        let updated = item["updatedAtMs"].as_i64().or_else(|| item["lastActivityAtMs"].as_i64()).unwrap_or(now_ms);
        let fp = format!("{updated}:{}", item["status"].as_str().unwrap_or(""));
        if tracker.custom_kv.get(&sid).map(String::as_str) == Some(fp.as_str()) {
            continue;
        }
        tracker.custom_kv.insert(sid.clone(), fp);
        let st = match item["status"].as_str() {
            Some("running" | "working" | "busy") => SessionStatus::Running,
            Some("error" | "failed") => SessionStatus::Error,
            _ => SessionStatus::Done,
        };
        let mut delta = SessionDelta::new(AgentKind::GrokBot, sid, st, "Grok Bot 会话", updated);
        delta.title_hint = item["name"].as_str().or_else(|| item["title"].as_str()).map(str::to_string);
        delta.client_surface = Some("Desktop".to_string());
        out.sessions.push(delta);
    }
}

/// Parses Grok Bot's cached weekly usage JSON (`schemaVersion` 2 or 3).
pub fn parse_grok_bot_quota(val: &Value, slot: &str, now_ms: i64) -> Option<AccountQuotaView> {
    if val["kind"] != "present" || !val["selectedTeamId"].is_null() {
        return None;
    }
    let observed = val["reading"]["readAtMs"].as_i64()?;
    let expires = val["expiresAtMs"].as_i64()?;
    if observed > now_ms || now_ms - observed >= 86_400_000 || expires <= now_ms {
        return None;
    }
    let u = &val["reading"]["usage"];
    let trial = u["isSandTrial"] == true;
    if !u["isSandTrial"].is_boolean() || u["isTeamSeat"] == true || (u["hasNonZeroIncludedLimit"] != true && !trial) {
        return None;
    }
    let pct = u["percentUsed"].as_f64().filter(|n| n.is_finite() && *n >= 0.0)?.clamp(0.0, 100.0);
    let reset_ms = u["nextResetMs"].as_i64().filter(|t| *t > 0);
    let mut windows = vec![QuotaWindow {
        label: if trial { "Trial usage limit" } else { "Weekly usage limit" }.to_string(),
        used_pct: Some(pct),
        remaining_pct: Some((100.0 - pct).max(0.0)),
        used: None,
        limit: None,
        unit: Some("%".to_string()),
        resets_at_ms: reset_ms,
    }];
    if let (Some(cap), Some(used_c)) = (
        u["onDemand"]["limitCents"].as_f64().filter(|c| *c > 0.0),
        u["onDemand"]["usedCents"].as_f64(),
    ) {
        let epct = (used_c / cap * 100.0).clamp(0.0, 100.0);
        windows.push(QuotaWindow {
            label: "Extra usage".to_string(),
            used_pct: Some(epct),
            remaining_pct: Some((100.0 - epct).max(0.0)),
            used: Some(used_c / 100.0),
            limit: Some(cap / 100.0),
            unit: Some("USD".to_string()),
            resets_at_ms: reset_ms,
        });
    }
    let plan = u["unifiedPlanName"]
        .as_str()
        .or_else(|| u["grokPlanLabel"].as_str().filter(|p| *p != "Grok Bot Plan"))
        .map(str::to_string);
    let slot_hash = format!("{:x}", Sha256::digest(slot.as_bytes()))[..12].to_string();
    Some(AccountQuotaView {
        id: format!("grok_bot:{slot_hash}"),
        agent: AgentKind::GrokBot,
        provider: "xAI Grok".to_string(),
        account_label: plan.clone(),
        plan,
        status: if pct >= 100.0 { QuotaStatus::RateLimited } else { QuotaStatus::Ok },
        windows,
        balance: None,
        balance_currency: None,
        note: Some("Cached from Grok Bot desktop persistence".to_string()),
        updated_at_ms: observed, reset_credits: None,
    })
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let Some(dir) = grok_bot_cache_dir(ctx) else { return Vec::new() };
    let Some(slot) = read_cache_entry(&dir, ACCOUNT_KEY, 1)
        .and_then(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_string))
    else { return Vec::new() };
    if let Some(live) = super::grok_weekly::poll_live(ctx, &slot) { return vec![live]; }
    let qkey = format!("{PREFIX}{}.weekly-usage.cache", pct_encode(&slot));
    read_cache_entry(&dir, &qkey, 3).or_else(|| read_cache_entry(&dir, &qkey, 2))
        .and_then(|val| parse_grok_bot_quota(&val, &slot, ctx.now_ms)).into_iter().collect()
}
