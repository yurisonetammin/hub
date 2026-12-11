import { byId, el, renderApprovalCard, renderFilters, renderMessages, renderRings, renderTree, t } from "/view.js";
import { renderTimeline } from "/timeline.js";

const storage = "agent-hud-remote-credential-v1";
let auth;
try { auth = JSON.parse(sessionStorage.getItem(storage)); } catch {}
let seq = 0, epoch = "", socket, reconnect, generation = 0, room = "", chat = "", filter = "all", tlFilter = "all";
let snapData = {}, tlData = {}, messages = [], refreshTimer, refreshSnap = false, refreshInbox = false;
let currentMode = "chat", inspTab = "timeline", filePath = "";

const notice = text => { byId("message").textContent = text; byId("message").hidden = !text; };
const connState = s => { byId("connection").dataset.state = s; };

function showPairing() {
  generation += 1; clearTimeout(reconnect); clearTimeout(refreshTimer);
  socket?.close(); socket = undefined; auth = null; sessionStorage.removeItem(storage);
  byId("pairing").hidden = false; byId("console").hidden = true; connState("off");
}

async function api(path, body, paired = true) {
  const headers = {};
  if (paired) {
    if (!auth) throw new Error(t("remote_pair_title"));
    headers.Authorization = "Bearer " + auth.bearer;
    headers["X-Agent-HUD-Fingerprint"] = auth.fingerprint;
  }
  if (body !== undefined) headers["Content-Type"] = "application/json";
  const res = await fetch(path, { method: body === undefined ? "GET" : "POST", headers, cache: "no-store", credentials: "omit", body: body === undefined ? undefined : JSON.stringify(body) });
  const data = await res.json();
  if (!res.ok) {
    if (res.status === 401 && paired) showPairing();
    throw new Error(data.message || t("remote_failed"));
  }
  return data;
}

function drawTree() {
  renderFilters(byId("engine-filters"), filter, next => { filter = next; drawTree(); });
  renderTree(byId("project-tree"), snapData.projects, filter, chat, (r, c) => perform(async () => {
    room = r; chat = c; setMode("chat"); await snapshot(); await loadTimeline();
  }));
}

function fillSelect(node, rows, val) {
  node.replaceChildren(...rows.map(([v, label]) => { const o = el("option", label); o.value = v; return o; }));
  node.value = val ?? "";
}

async function snapshot() {
  const q = new URLSearchParams();
  if (room) q.set("room", room);
  if (chat) q.set("chat", chat);
  const data = await api("/snapshot?" + q);
  snapData = data;
  room = data.room || "";
  if (!chat && data.chats?.length) { chat = data.chats[0].id; return snapshot(); }
  byId("host-title").textContent = data.hostname || "Agent HUD";
  renderRings(byId("quota-rings"), data.quotaRings);
  drawTree();
  const c = data.chat;
  const dot = byId("chat-badge");
  dot.dataset.engine = c?.engine || "codex";
  byId("stage-title").textContent = c?.name || t("title");
  byId("stage-sub").textContent = c ? `${c.engine}` : "";
  const st = byId("stage-status");
  st.hidden = !c?.status;
  if (c?.status) { st.textContent = t("managed_" + c.status); st.dataset.state = c.status; }
  const running = ["running", "approval", "stopping"].includes(c?.status);
  byId("stop").hidden = !running;
  byId("send-btn").hidden = running;
  byId("send").hidden = !chat;
  messages = c?.messages ?? [];
  renderMessages(byId("messages"), messages);
  const inline = byId("inline-approval");
  if (c?.approval) {
    inline.hidden = false;
    inline.replaceChildren(renderApprovalCard({ kind: "managed_approval", id: c.id, room, bot: c.name, approval: c.approval, desktopOnly: c.approval.high_risk }, resolveItem, stopChat));
  } else { inline.hidden = true; inline.replaceChildren(); }
  fillSelect(byId("pref-model"), [["", t("effort_default")], ["claude-opus-4-1", "Opus"], ["claude-sonnet-4-5", "Sonnet"], ["gpt-5.3-codex", "GPT-5.3"]], c?.model || "");
  fillSelect(byId("pref-effort"), [["", t("effort_default")], ["low", t("effort_low")], ["medium", t("effort_medium")], ["high", t("effort_high")]], c?.reasoning || "");
  fillSelect(byId("pref-sandbox"), [["workspace-write", t("perm_default")], ["read-only", t("perm_readonly")], ["danger-full-access", t("perm_full")]], c?.sandbox || "workspace-write");
  if (inspTab === "tasks") drawTasks();
  if (!socket || socket.readyState !== WebSocket.OPEN) { epoch = data.epoch; seq = data.seq; }
}

const resolveItem = (item, accept, answer = "") => perform(async () => {
  await api("/resolve", { kind: item.kind, id: item.id, gate: item.gate, room: item.room, token: item.approval?.token, accept, answer });
  schedule(true, true);
});
const stopChat = id => perform(async () => { if (id) await api("/chat/stop", { chat: id }); });

async function attention() {
  const data = await api("/attention");
  byId("inbox-dot").hidden = !data.items.length;
  byId("inbox-view").replaceChildren(...(data.items.length ? data.items.map(item => renderApprovalCard(item, resolveItem, stopChat)) : [el("p", t("inbox_empty"), "muted")]));
}

async function loadTimeline() {
  const q = new URLSearchParams();
  if (room) q.set("room", room);
  if (chat) q.set("chat", chat);
  tlData = await api("/timeline?" + q);
  drawTimeline();
}

function drawTimeline() {
  renderTimeline(byId("tl-filters"), byId("tl-list"), tlData, tlFilter, f => { tlFilter = f; drawTimeline(); }, t, (r, c) => perform(async () => {
    room = r; chat = c; setMode("chat"); await snapshot();
  }));
}

function drawTasks() {
  const rows = snapData.tasks || [];
  byId("pane-tasks").replaceChildren(...(rows.length ? rows.map(row => {
    const card = el("div", null, "task-item");
    card.append(el("strong", `@${row.bot || "bot"} · ${t("status_" + (row.status || "queued"))}`), el("div", row.text, "muted"));
    return card;
  }) : [el("p", t("empty_room"), "muted")]));
}

async function loadFiles(nextPath = filePath) {
  if (!room) return;
  filePath = nextPath;
  const q = new URLSearchParams({ room });
  if (filePath) q.set("path", filePath);
  const data = await api("/files?" + q);
  const nodes = [];
  if (filePath) {
    const up = el("button", "..", "file-row"); up.type = "button";
    up.onclick = () => perform(() => loadFiles(filePath.split("/").slice(0, -1).join("/")));
    nodes.push(up);
  }
  for (const e of data.entries || []) {
    const btn = el("button", e.dir ? `${e.name}/` : e.name, "file-row"); btn.type = "button";
    const child = filePath ? `${filePath}/${e.name}` : e.name;
    btn.onclick = () => perform(async () => {
      if (e.dir) await loadFiles(child);
      else {
        const preview = await api(`/files?${new URLSearchParams({ room, path: child, op: "read" })}`);
        byId("pane-files").replaceChildren(...nodes, el("pre", (preview.text || "").slice(0, 6000), "code-pre"));
      }
    });
    nodes.push(btn);
  }
  byId("pane-files").replaceChildren(...nodes);
}

async function loadDiff() {
  if (!room) return;
  const q = new URLSearchParams({ room });
  if (chat) q.set("chat", chat);
  const data = await api("/diff/summary?" + q);
  byId("diff-summary").textContent = [data.status, data.stat].filter(Boolean).join("\n\n") || t("tl_empty");
}

function schedule(snap, inbox) {
  refreshSnap ||= snap; refreshInbox ||= inbox;
  if (refreshTimer) return;
  refreshTimer = setTimeout(() => {
    refreshTimer = undefined;
    const s = refreshSnap, i = refreshInbox;
    refreshSnap = refreshInbox = false;
    void perform(async () => { if (s) { await snapshot(); if (inspTab === "timeline") await loadTimeline(); } if (i) await attention(); });
  }, 250);
}

async function connect() {
  if (!auth) return;
  const attempt = ++generation, creds = auth;
  let ticket;
  try { ({ ticket } = await api("/ws-ticket", {})); }
  catch (err) { if (attempt === generation && auth) reconnect = setTimeout(() => void perform(connect), 2000); throw err; }
  if (attempt !== generation || creds !== auth) return;
  socket = new WebSocket(`wss://${location.host}/ws?${new URLSearchParams({ since: String(seq), epoch })}`, ["agent-hud-v1", "ticket." + ticket, "fp." + creds.fingerprint]);
  socket.onopen = () => { notice(""); connState("ok"); };
  socket.onmessage = msg => {
    if (attempt !== generation) return;
    const data = JSON.parse(msg.data);
    if (data.type === "resync") { epoch = data.epoch; seq = data.seq; schedule(true, true); return; }
    const ev = data.event;
    if (!ev || ev.seq <= seq) return;
    seq = ev.seq;
    if (ev.chat === chat && ev.type === "chat_delta") {
      const prior = messages.find(m => m.key === ev.key);
      if (prior) prior.text += ev.delta; else messages.push({ key: ev.key, role: ev.role || "assistant", text: ev.delta });
      renderMessages(byId("messages"), messages);
    } else if (["chat_item", "chat_state", "task_updated", "room_changed", "attention_changed"].includes(ev.type)) {
      schedule(true, true);
    }
  };
  socket.onclose = () => { if (attempt !== generation || !auth) return; socket = undefined; connState("warn"); reconnect = setTimeout(() => void perform(connect), 1500); };
}

function setMode(mode) {
  currentMode = mode;
  byId("inbox-view").hidden = mode !== "inbox";
  byId("chat-view").hidden = mode !== "chat";
  byId("rail-inbox").setAttribute("aria-pressed", String(mode === "inbox"));
  byId("rail-chat").setAttribute("aria-pressed", String(mode === "chat"));
}

function setInsp(tab) {
  inspTab = tab;
  for (const id of ["timeline", "tasks", "diff", "files"]) {
    byId("pane-" + id).hidden = id !== tab;
    byId("tab-" + id).setAttribute("aria-pressed", String(id === tab));
  }
  if (tab === "timeline") void perform(loadTimeline);
  if (tab === "tasks") drawTasks();
  if (tab === "diff") void perform(loadDiff);
  if (tab === "files") void perform(() => loadFiles(""));
}

async function perform(fn) {
  notice("");
  try { await fn(); } catch (err) { notice(err instanceof Error ? err.message : t("remote_failed")); }
}

async function start() {
  byId("pairing").hidden = true; byId("console").hidden = false; connState("warn");
  await snapshot(); await attention(); await loadTimeline(); await connect();
}

const pair = byId("pair");
const invite = new URLSearchParams(location.hash.slice(1));
pair.elements.code.value = invite.get("code") || "";
pair.elements.fingerprint.value = invite.get("fp") || "";
if (location.hash) history.replaceState(null, "", location.pathname);
pair.addEventListener("submit", e => {
  e.preventDefault();
  void perform(async () => {
    const form = new FormData(pair);
    const fp = String(form.get("fingerprint")).replaceAll(":", "").trim().toLowerCase();
    const id = await api("/identity", undefined, false);
    if (id.fingerprint !== fp) throw new Error(t("remote_pin_mismatch"));
    auth = await api("/pair", { code: String(form.get("code")).trim(), name: form.get("name"), fingerprint: fp }, false);
    sessionStorage.setItem(storage, JSON.stringify(auth)); pair.reset(); await start();
  });
});

byId("rail-inbox").onclick = () => { setMode("inbox"); void perform(attention); };
byId("rail-chat").onclick = () => setMode("chat");
byId("toggle-side").onclick = () => { byId("console").dataset.sidebar = byId("console").dataset.sidebar === "open" ? "closed" : "open"; };
byId("open-side").onclick = () => { byId("console").dataset.sidebar = "open"; };
byId("toggle-insp").onclick = () => { byId("console").dataset.inspector = byId("console").dataset.inspector === "open" ? "closed" : "open"; };
byId("close-insp").onclick = () => { byId("console").dataset.inspector = "closed"; };
byId("theme-toggle").onclick = () => { document.documentElement.dataset.theme = document.documentElement.dataset.theme === "light" ? "dark" : "light"; };
byId("forget-browser").onclick = () => showPairing();
for (const id of ["timeline", "tasks", "diff", "files"]) byId("tab-" + id).onclick = () => setInsp(id);
byId("refresh-diff").onclick = () => void perform(loadDiff);
byId("stop").onclick = () => void stopChat(chat);
for (const [elId, key] of [["pref-model", "model"], ["pref-effort", "reasoning"], ["pref-sandbox", "sandbox"]]) {
  byId(elId).onchange = e => void perform(async () => { await api("/chat/prefs", { chat, [key]: e.target.value }); await snapshot(); });
}

const send = byId("send");
send.addEventListener("submit", e => {
  e.preventDefault();
  const text = send.elements.text.value;
  if (!chat || !text.trim()) return;
  void perform(async () => { await api("/chat/send", { chat, text, request: crypto.randomUUID() }); send.reset(); schedule(true, false); });
});

const Speech = window.SpeechRecognition || window.webkitSpeechRecognition;
if (Speech) {
  const btn = byId("dictate"); btn.hidden = false;
  btn.onclick = () => { try { const r = new Speech(); r.lang = document.documentElement.lang; r.onresult = e => { send.elements.text.value += " " + e.results[0][0].transcript; }; r.start(); } catch {} };
}

if (invite.has("code")) showPairing(); else if (auth) void perform(start); else showPairing();
if ("serviceWorker" in navigator) void navigator.serviceWorker.register("/sw.js").catch(() => {});
