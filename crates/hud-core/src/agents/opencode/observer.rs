use crate::agents::types::{ScanOutput, SessionDelta, TrackerState};
use crate::protocol::{AgentKind, SessionStatus};
use serde_json::Value;
use std::fs;
use std::path::Path;

pub const OBSERVER_MARKER_PREFIX: &str = "// Agent HUD ";

/// Shared OpenCode v1 (`server`) + v2 (`setup`) observer plugin body matching
/// `agenthub/opencode/observer.js`. Writes completed turn JSON records into
/// `<data_home>/<FOLDER>/agent-hud/turns/<sha256>.json`.
const OBSERVER_CORE_JS: &str = r#"import { mkdirSync, writeFileSync, renameSync, readdirSync, statSync, unlinkSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { createHash } from "node:crypto";

function inbox() {
  const base = process.env.XDG_DATA_HOME || join(homedir(), ".local", "share");
  const directory = join(base, FOLDER, "agent-hud", "turns");
  try {
    for (const name of readdirSync(directory)) {
      if (/^[a-f0-9]{64}\.json$/.test(name) && statSync(join(directory, name)).mtimeMs < Date.now() - 7 * 86400000) {
        unlinkSync(join(directory, name));
      }
    }
  } catch {}
  return {
    write(record) {
      try {
        mkdirSync(directory, { recursive: true, mode: 0o700 });
        const name = createHash("sha256").update(record.sessionID + "\0" + record.turnID).digest("hex");
        const file = join(directory, name + ".json");
        const tmp = file + "." + process.pid + ".tmp";
        writeFileSync(tmp, JSON.stringify(record), { mode: 0o600 });
        renameSync(tmp, file);
      } catch {}
    },
  };
}

async function server(input) {
  const turns = inbox();
  const sessions = new Map();
  const get = (id) => sessions.get(id) || (sessions.set(id, {}), sessions.get(id));
  function settle(id, val) {
    const { reply, prompt, startedAtMs } = val;
    if (reply && !reply.completedAtMs && (!prompt || reply.parentID === prompt.id)) { val.waiting = true; return; }
    val.reply = val.prompt = val.startedAtMs = val.waiting = undefined;
    if (!reply || val.child || (prompt && reply.parentID !== prompt.id)) return;
    const record = {
      version: 1, sessionID: SOURCE + ":" + id, workspace: val.directory || input?.directory, title: val.title,
      model: reply.modelID, providerID: reply.providerID, turnID: reply.parentID || reply.id,
      startedAtMs: startedAtMs || reply.createdAtMs || reply.completedAtMs, completedAtMs: Date.now(),
    };
    if (reply.error) {
      turns.write({ ...record, state: "ended", stopReason: reply.error === "MessageAbortedError" ? "aborted" : "error" });
      return;
    }
    if (reply.summary || reply.finish !== "stop") return;
    turns.write(record);
  }
  return {
    event: async (payload) => {
      try {
        const ev = payload?.event, p = ev?.properties || {}, info = p.info || {};
        if ((ev?.type === "session.created" || ev?.type === "session.updated") && info.id) {
          Object.assign(get(info.id), { child: !!info.parentID, title: info.title, directory: info.directory });
        } else if (ev?.type === "message.updated" && info.sessionID && info.id) {
          const val = get(info.sessionID), createdAtMs = info.time?.created || 0;
          if (info.role === "user") val.prompt = { id: info.id, createdAtMs };
          if (info.role === "assistant") {
            val.reply = {
              id: info.id, parentID: info.parentID, modelID: info.modelID, providerID: info.providerID,
              finish: info.finish, error: info.error ? String(info.error.name || "error") : undefined,
              summary: info.summary === true, createdAtMs, completedAtMs: info.time?.completed,
            };
            if (val.waiting && val.reply.completedAtMs) settle(info.sessionID, val);
          }
        } else if (ev?.type === "session.status" || ev?.type === "session.idle") {
          const type = ev.type === "session.idle" ? "idle" : p.status?.type;
          if (type === "busy" && p.sessionID) { const v = get(p.sessionID); v.startedAtMs ||= Date.now(); v.waiting = undefined; }
          if (type === "idle" && sessions.has(p.sessionID)) settle(p.sessionID, sessions.get(p.sessionID));
        }
      } catch {}
    },
  };
}

function setup(ctx) {
  if (!ctx?.event?.subscribe || !ctx.session) return;
  const turns = inbox(), started = new Map(), ctrl = new AbortController();
  (async () => {
    const types = ["session.execution.started", "session.execution.succeeded", "session.execution.failed", "session.execution.interrupted"];
    for await (const ev of ctx.event.subscribe({ types, signal: ctrl.signal })) {
      try {
        const id = ev?.data?.sessionID, at = ev?.created || Date.now();
        if (!id) continue;
        if (ev.type === "session.execution.started") { started.set(id, at); continue; }
        const startedAtMs = started.get(id) || at;
        started.delete(id);
        const info = await ctx.session.get({ sessionID: id });
        if (!info || info.parentID) continue;
        const stopReason = { "session.execution.failed": "error", "session.execution.interrupted": "aborted" }[ev.type];
        turns.write({
          version: 1, sessionID: SOURCE + ":" + id, workspace: info.location?.directory || ctx.location?.directory,
          title: info.title, turnID: ev.id || String(at), startedAtMs, completedAtMs: Date.now(),
          ...(stopReason ? { state: "ended", stopReason } : {}),
        });
      } catch {}
    }
  })().catch(() => {});
  return () => ctrl.abort();
}
"#;

const OPENCODE_V1_V2_EXPORT_JS: &str = r#"let plugin = server;
try {
  await import("@opencode/plugin");
  plugin = { id: "agent-hud", setup, server };
} catch {}
export { plugin as default };
"#;

/// Returns the compatible observer plugin script for OpenCode (v1+v2 auto-export),
/// Kilo Code, or MiMo Code. Returns `None` for TeleAgent (does not load plugins).
pub fn observer_script(kind: AgentKind) -> Option<String> {
    let (label, source, export_tail) = match kind {
        AgentKind::OpenCode => ("OpenCode", "opencode", OPENCODE_V1_V2_EXPORT_JS),
        AgentKind::Kilo => ("Kilo Code", "kilo", "export const AgentHUDSessionObserver = server;\n"),
        AgentKind::MimoCode => ("MiMo Code", "mimocode", "export const AgentHUDSessionObserver = server;\n"),
        _ => return None,
    };
    Some(format!(
        "{OBSERVER_MARKER_PREFIX}{label} session observer\n\
         const SOURCE = \"{source}\", FOLDER = \"{source}\";\n\
         {OBSERVER_CORE_JS}{export_tail}"
    ))
}

/// Parses one observer turn JSON record written to `agent-hud/turns/<hash>.json`.
pub fn parse_turn_record(val: &Value, kind: AgentKind) -> Option<SessionDelta> {
    let session_id = val["sessionID"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let completed_ms = val["completedAtMs"]
        .as_i64()
        .filter(|t| *t > 0)?;
    let started_ms = val["startedAtMs"].as_i64().filter(|t| *t > 0);
    let duration_ms = started_ms.and_then(|s| (completed_ms > s).then_some((completed_ms - s) as u64));

    let stop_reason = val["stopReason"].as_str();
    let (status, activity) = match (val["state"].as_str(), stop_reason) {
        (Some("ended"), Some("error")) => (SessionStatus::Error, format!("{} 回合出错", kind.label())),
        (Some("ended"), Some("aborted")) => (SessionStatus::Idle, format!("{} 回合已中止", kind.label())),
        _ => (SessionStatus::Done, format!("{} 回合已完成", kind.label())),
    };

    let mut delta = SessionDelta::new(kind, session_id, status, activity, completed_ms);
    delta.cwd = val["workspace"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    delta.title_hint = val["title"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    delta.model = val["model"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    delta.last_duration_ms = duration_ms;
    delta.client_surface = Some("CLI".to_string());
    Some(delta)
}

/// Scans `<data_dir>/agent-hud/turns/*.json` emitted by the OpenCode observer plugin.
pub fn scan_turn_dir(dir: &Path, kind: AgentKind, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let key = format!("oc:turn:{}", path.display());
        if !tracker.seen_ids.insert(key) {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        if let Some(delta) = parse_turn_record(&val, kind) {
            out.sessions.push(delta);
        }
    }
    out
}
