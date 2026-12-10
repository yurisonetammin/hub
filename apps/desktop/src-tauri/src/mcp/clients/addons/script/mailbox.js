import * as fs from "node:fs";
import * as path from "node:path";
import { randomUUID, createHash } from "node:crypto";

const channel = __AGENT_HUD_CHANNEL__;
const validId = (value) => typeof value === "string" && /^[A-Za-z0-9_-]{1,180}$/.test(value);
const mailPath = (kind, ...parts) => path.join(channel, kind, ...parts);

function read(file) {
  try {
    if (fs.statSync(file).size > 512 * 1024) return undefined;
    return JSON.parse(fs.readFileSync(file, "utf8"));
  } catch {
    return undefined;
  }
}

function remove(file) {
  try { fs.unlinkSync(file); } catch {}
}

function write(file, data) {
  const temporary = file + "." + randomUUID() + ".tmp";
  try {
    fs.mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
    fs.writeFileSync(temporary, JSON.stringify(data), { mode: 0o600 });
    fs.renameSync(temporary, file);
  } catch (error) {
    remove(temporary);
    throw error;
  }
}

function list(folder) {
  try { return fs.readdirSync(folder).filter((file) => file.endsWith(".json")); }
  catch { return []; }
}

function checkIn(session, fields) {
  if (!validId(session)) return;
  try { write(mailPath("sessions", session + ".json"), { ...fields, at: Date.now(), pid: process.pid, version: 1 }); }
  catch {}
}

function stopCheckIn(session) {
  if (!validId(session)) return;
  const file = mailPath("sessions", session + ".json");
  if (read(file)?.pid === process.pid) remove(file);
}

function take(folder) {
  const pending = [];
  for (const filename of list(folder)) {
    const id = filename.slice(0, -5);
    if (!id.startsWith("m-") || !validId(id)) continue;
    const file = path.join(folder, filename);
    const record = read(file);
    if (typeof record?.text !== "string" || record.id !== id || typeof record.expiresAt !== "number") continue;
    pending.push({ file, at: record.at, id });
  }
  pending.sort((first, next) => first.at - next.at || first.id.localeCompare(next.id));
  for (const { file, id } of pending) {
    try { fs.closeSync(fs.openSync(file + ".claim", "wx", 0o600)); }
    catch { continue; }
    const record = read(file);
    if (typeof record?.text !== "string" || record.id !== id) continue;
    if (record.expiresAt <= Date.now()) {
      try { write(file, { expiredAt: Date.now() }); } catch {}
      continue;
    }
    const takenAt = Date.now();
    const report = (fields) => {
      try { write(file, { takenAt, ...fields }); } catch {}
    };
    report({});
    return { ...record, id, report };
  }
}

function prune(folder) {
  const cutoff = Date.now() - 7 * 86_400_000;
  for (const filename of list(folder)) {
    if (!/^m-[a-zA-Z0-9_-]{1,178}\.json$/.test(filename)) continue;
    const file = path.join(folder, filename);
    try {
      if (fs.statSync(file).mtimeMs >= cutoff) continue;
      remove(file);
      remove(file + ".claim");
    } catch {}
  }
}

function mailbox(session) {
  if (!validId(session)) return undefined;
  return take(mailPath("prompts", session));
}

function noteCall(session, tool, args, call) {
  const match = /^(?:mcp__)?agent[-_]hud(?:__|_)(list_sessions|list_models|send_message|start_session|list_sent_messages|get_replies)$/.exec(String(tool));
  if (!validId(session) || !match || typeof call !== "string") return;
  const id = createHash("sha256").update(call).digest("hex");
  const file = mailPath("calls", String(process.pid), id + ".json");
  try { write(file, { session, tool: match[1], arguments: args ?? {}, at: Date.now(), version: 1 }); }
  catch { return; }
  return file;
}

function clearCall(call) {
  if (typeof call !== "string") return;
  const id = createHash("sha256").update(call).digest("hex");
  remove(mailPath("calls", String(process.pid), id + ".json"));
}

function repeat(callback, interval) {
  let running = false;
  const run = async () => {
    if (running) return;
    running = true;
    try { await callback(); } catch {} finally { running = false; }
  };
  const timer = setInterval(run, interval);
  timer.unref?.();
  void run();
  return () => clearInterval(timer);
}

