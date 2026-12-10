use crate::agents::common::{
    file_mtime_ms, make_event_key, parse_rfc3339_ms, project_from_cwd, with_readonly_sqlite,
};
use crate::agents::types::{
    AccountQuotaView, QuotaStatus, QuotaWindow, ScanContext, ScanOutput, SessionDelta,
    TrackerState, UsageDelta,
};
use crate::protocol::{AgentKind, SessionStatus};
use base64::Engine;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_STATUS_BYTES: u64 = 2 * 1024 * 1024;

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    for db_path in devin_db_paths(ctx) {
        if db_path.is_file() {
            scan_sessions_db(&db_path, tracker, &mut out);
        }
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    ctx.homes
        .iter()
        .find_map(|h| read_cached_status_dir(&h.join(".cache/devin/cli"), ctx.now_ms))
        .into_iter()
        .collect()
}

fn devin_db_paths(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(ref local) = ctx.local_appdata { paths.push(local.join("devin/cli/sessions.db")); }
    if let Some(ref appdata) = ctx.appdata { paths.push(appdata.join("devin/cli/sessions.db")); }
    for home in &ctx.homes {
        paths.push(home.join(".local/share/devin/cli/sessions.db"));
    }
    paths.sort();
    paths.dedup();
    paths
}

pub(crate) fn scan_sessions_db(db_path: &Path, tracker: &mut TrackerState, out: &mut ScanOutput) {
    let kv_key = format!("devin:row_id:{}", db_path.display());
    let after: i64 = tracker.custom_kv.get(&kv_key).and_then(|s| s.parse().ok()).unwrap_or(0);

    let rows_res = with_readonly_sqlite(db_path, |conn| {
        let mut stmt = conn
            .prepare(
                "SELECT n.row_id, n.session_id, n.created_at, n.chat_message, s.title, s.working_directory \
                 FROM message_nodes n LEFT JOIN sessions s ON s.id = n.session_id \
                 WHERE n.row_id > ?1 ORDER BY n.row_id ASC LIMIT 500",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([after]).map_err(|e| e.to_string())?;
        let mut collected = Vec::new();
        while let Ok(Some(row)) = rows.next() {
            collected.push((
                row.get::<_, i64>(0).unwrap_or(0),
                row.get::<_, Option<String>>(1).ok().flatten(),
                row.get::<_, Option<String>>(2).ok().flatten(),
                row.get::<_, Option<String>>(3).ok().flatten(),
                row.get::<_, Option<String>>(4).ok().flatten(),
                row.get::<_, Option<String>>(5).ok().flatten(),
            ));
        }
        Ok(collected)
    });

    let Ok(rows) = rows_res else { return };
    let mut max_row_id = after;
    let mut latest_by_session: HashMap<String, SessionDelta> = HashMap::new();
    let fallback_ts = file_mtime_ms(db_path);

    for (row_id, sid_opt, created_at, msg_raw, title, cwd) in rows {
        max_row_id = max_row_id.max(row_id);
        let Some(raw_sid) = sid_opt.filter(|s| !s.trim().is_empty()) else { continue };
        let Some(msg) = msg_raw.and_then(|s| serde_json::from_str::<Value>(&s).ok()) else { continue };
        let session_id = format!("devin:{raw_sid}");
        let meta = msg.get("metadata").unwrap_or(&Value::Null);
        let ts_ms = meta["created_at"]
            .as_str()
            .and_then(parse_rfc3339_ms)
            .or_else(|| created_at.as_deref().and_then(parse_rfc3339_ms))
            .unwrap_or(fallback_ts);
        let model = meta["generation_model"].as_str().unwrap_or("claude-sonnet-4").to_string();

        let mut duration_ms = None;
        if let Some(metrics) = meta.get("metrics").filter(|m| m.is_object()) {
            let (in_tok, out_tok, cache_r, cache_w) = extract_metrics(metrics);
            duration_ms = metrics["total_time_ms"].as_u64().filter(|&ms| ms > 0);
            if in_tok > 0 || out_tok > 0 || cache_r > 0 || cache_w > 0 {
                let stable = meta["request_id"].as_str().or_else(|| msg["message_id"].as_str());
                let event_key = make_event_key(
                    AgentKind::Devin, &session_id, stable, "sessions", row_id.max(0) as u64,
                );
                out.usages.push(UsageDelta { tools: Vec::new(),
                    event_key, timestamp_ms: ts_ms, agent: AgentKind::Devin,
                    session_id: session_id.clone(),
                    project: project_from_cwd(AgentKind::Devin, cwd.as_deref()),
                    model: model.clone(), input_tokens: in_tok, output_tokens: out_tok,
                    reasoning_tokens: 0, cache_read_tokens: cache_r, cache_write_tokens: cache_w,
                    model_provider: None, is_local_free: false, duration_ms,
                    context_window: None, compacted: false,
                });
            }
        }

        let mut delta = SessionDelta::new(
            AgentKind::Devin, session_id.clone(), SessionStatus::Running,
            format!("Devin 会话活动 ({model})"), ts_ms,
        );
        delta.cwd = cwd;
        delta.title_hint = title;
        delta.model = Some(model);
        delta.last_duration_ms = duration_ms;
        latest_by_session.insert(session_id, delta);
    }

    if max_row_id > after {
        tracker.custom_kv.insert(kv_key, max_row_id.to_string());
    }
    out.sessions.extend(latest_by_session.into_values());
}

fn extract_metrics(metrics: &Value) -> (u64, u64, u64, u64) {
    if metrics["input_tokens"].is_null() && !metrics["total_prompt_tokens"].is_null() {
        let total_in = metrics["total_prompt_tokens"].as_u64().unwrap_or(0);
        let read = metrics["total_cached_tokens"].as_u64().unwrap_or(0);
        if read > total_in { return (0, 0, 0, 0); }
        (total_in - read, metrics["total_completion_tokens"].as_u64().unwrap_or(0), read, 0)
    } else {
        (
            metrics["input_tokens"].as_u64().unwrap_or(0),
            metrics["output_tokens"].as_u64().unwrap_or(0),
            metrics["cache_read_tokens"].as_u64().unwrap_or(0),
            metrics["cache_creation_tokens"].as_u64().unwrap_or(0),
        )
    }
}

pub(crate) fn read_cached_status_dir(dir: &Path, now_ms: i64) -> Option<AccountQuotaView> {
    let mut files: Vec<(i64, PathBuf)> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_str()?;
            if !name.starts_with("user_status.") || !name.ends_with(".bin") { return None; }
            (fs::metadata(&p).ok()?.len() <= MAX_STATUS_BYTES).then(|| (file_mtime_ms(&p), p))
        })
        .collect();
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (mtime, path) in files {
        let parsed: Value = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
        if let Some(view) = parse_user_status_json(&parsed, mtime.max(now_ms)) {
            return Some(view);
        }
    }
    None
}

pub(crate) fn parse_user_status_json(parsed: &Value, now_ms: i64) -> Option<AccountQuotaView> {
    let payload = base64::engine::general_purpose::STANDARD.decode(parsed["payload"].as_str()?).ok()?;
    let root = decode_proto_fields(&payload);
    let sub = decode_proto_fields(root.get(&13).and_then(ProtoVal::as_bytes)?);
    let plan = sub
        .get(&1)
        .and_then(ProtoVal::as_bytes)
        .map(decode_proto_fields)
        .and_then(|m| m.get(&2).and_then(ProtoVal::as_str))
        .map(str::to_owned);
    let email = root
        .get(&7)
        .and_then(ProtoVal::as_str)
        .or_else(|| root.get(&3).and_then(ProtoVal::as_str))
        .map(str::to_owned);
    let observed = parsed["fetched_at_secs"]
        .as_f64()
        .filter(|n| *n > 0.0 && *n <= 253_402_300_799.0)
        .map(|n| (n * 1000.0) as i64)
        .unwrap_or(now_ms);

    let mut windows = Vec::new();
    for (pct_f, rst_f, label) in [(14, 17, "Daily"), (15, 18, "Weekly")] {
        let reset_ms = sub
            .get(&rst_f)
            .and_then(ProtoVal::as_varint)
            .filter(|&n| n > 0 && n <= 253_402_300_799)
            .map(|n| (n * 1000) as i64);
        let used_pct = sub
            .get(&pct_f)
            .and_then(ProtoVal::as_varint)
            .filter(|&n| n <= 100)
            .map(|n| (100 - n) as f64)
            .or_else(|| (!sub.contains_key(&pct_f) && reset_ms.is_some()).then_some(100.0));
        if used_pct.is_none() && reset_ms.is_none() { continue; }
        windows.push(QuotaWindow {
            label: label.into(), used_pct,
            remaining_pct: used_pct.map(|u| (100.0 - u).clamp(0.0, 100.0)),
            used: None, limit: None, unit: Some("%".into()), resets_at_ms: reset_ms,
        });
    }
    if plan.is_none() && windows.is_empty() { return None; }
    let status = if windows.iter().any(|window| window.used_pct == Some(100.0)) {
        QuotaStatus::RateLimited
    } else { QuotaStatus::Ok };
    Some(AccountQuotaView {
        id: format!("devin:{}", email.as_deref().unwrap_or("default")),
        agent: AgentKind::Devin, provider: "Devin".into(), account_label: email, plan,
        status, windows, balance: None, balance_currency: None,
        note: Some("Read from Devin CLI cache".into()), updated_at_ms: observed, reset_credits: None,
    })
}

enum ProtoVal<'a> { Varint(u64), Bytes(&'a [u8]) }
impl<'a> ProtoVal<'a> {
    fn as_varint(&self) -> Option<u64> { match *self { Self::Varint(v) => Some(v), _ => None } }
    fn as_bytes(&self) -> Option<&'a [u8]> { match *self { Self::Bytes(b) => Some(b), _ => None } }
    fn as_str(&self) -> Option<&'a str> { std::str::from_utf8(self.as_bytes()?).ok().filter(|s| !s.trim().is_empty()) }
}

fn decode_proto_fields(mut input: &[u8]) -> HashMap<u32, ProtoVal<'_>> {
    let mut map = HashMap::new();
    while !input.is_empty() {
        let Some((tag, rest)) = read_varint(input) else { break };
        input = rest;
        let field = (tag >> 3) as u32;
        match tag & 0x07 {
            0 => {
                let Some((val, r)) = read_varint(input) else { break };
                map.insert(field, ProtoVal::Varint(val));
                input = r;
            }
            2 => {
                let Some((len, r)) = read_varint(input) else { break };
                let len = len as usize;
                if r.len() < len { break; }
                map.insert(field, ProtoVal::Bytes(&r[..len]));
                input = &r[len..];
            }
            1 if input.len() >= 8 => input = &input[8..],
            5 if input.len() >= 4 => input = &input[4..],
            _ => break,
        }
    }
    map
}

fn read_varint(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let (mut out, mut shift) = (0u64, 0u32);
    for (idx, &b) in bytes.iter().enumerate() {
        out |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 { return Some((out, &bytes[idx + 1..])); }
        shift += 7;
        if shift >= 64 { return None; }
    }
    None
}
