import { byId, t, tab, options, transcript, showAttention } from "/view.js";

const storage = "agent-hud-remote-credential-v1";
let auth;
try { auth = JSON.parse(sessionStorage.getItem(storage)); } catch {}
let seq = 0;
let epoch = "";
let socket;
let reconnect;
let generation = 0;
let room = "";
let chat = "";
let messages = [];
let attentionSignature = "";
let refreshTimer;
let refreshAttention = false;
let refreshSnapshot = false;
let renderScheduled = false;

function notice(text) {
  byId("message").textContent = text;
  byId("message").hidden = !text;
}
function connection(key) { byId("connection").textContent = t(key); }

function showPairing() {
  generation += 1;
  clearTimeout(reconnect);
  clearTimeout(refreshTimer);
  socket?.close();
  socket = undefined;
  auth = null;
  sessionStorage.removeItem(storage);
  byId("pairing").hidden = false;
  byId("console").hidden = true;
  connection("remote_disconnected");
}

async function api(path, body, paired = true) {
  const headers = {};
  if (paired) {
    if (!auth) throw new Error(t("remote_pair_title"));
    headers.Authorization = "Bearer " + auth.bearer;
    headers["X-Agent-HUD-Fingerprint"] = auth.fingerprint;
  }
  if (body !== undefined) headers["Content-Type"] = "application/json";
  const response = await fetch(path, {
    method: body === undefined ? "GET" : "POST", headers, cache: "no-store", credentials: "omit",
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const data = await response.json();
  if (!response.ok) {
    if (response.status === 401 && paired) showPairing();
    const key = { unauthorized:"remote_disconnected", pairing_denied:"remote_pair_invalid",
      desktop_approval_required:"remote_desktop_required", approval_changed:"remote_approval_changed" }[data.error];
    throw new Error(key ? t(key) : data.message || t("remote_failed"));
  }
  return data;
}

async function snapshot() {
  const selectedRoom = room;
  const selectedChat = chat;
  const query = new URLSearchParams();
  if (selectedRoom) query.set("room", selectedRoom);
  if (selectedChat) query.set("chat", selectedChat);
  let data;
  try { data = await api("/snapshot?" + query); }
  catch (error) {
    if (selectedChat && selectedChat === chat && auth) {
      chat = "";
      return snapshot();
    }
    throw error;
  }
  if (room !== selectedRoom || chat !== selectedChat) return;
  room = data.room || "";
  const rooms = data.projects.flatMap(project => project.rooms.map(row => ({ id:row.id, name:project.name + " · " + row.name })));
  options(byId("room"), rooms, room, t("remote_room"));
  options(byId("chat"), data.chats, chat, t("remote_chat"));
  if (!chat && data.chats.length === 1) {
    chat = data.chats[0].id;
    return snapshot();
  }
  byId("stop").disabled = !chat || !["running","approval","stopping"].includes(data.chat?.status);
  byId("send").hidden = !chat;
  messages = data.chat?.messages ?? [];
  drawMessages();
  if (!socket || socket.readyState !== WebSocket.OPEN) {
    epoch = data.epoch;
    seq = data.seq;
  }
}

async function attention() {
  const data = await api("/attention");
  const signature = JSON.stringify(data.items);
  if (signature === attentionSignature) return;
  attentionSignature = signature;
  showAttention(data.items,
    (item, accept, answer = "") => perform(async () => {
      await api("/resolve",{kind:item.kind,id:item.id,gate:item.gate,room:item.room,token:item.approval?.token,accept,answer});
      schedule(false,true);
    }),
    id => perform(() => stop(id)));
}

function drawMessages() {
  if (renderScheduled) return;
  renderScheduled = true;
  requestAnimationFrame(() => {
    renderScheduled = false;
    transcript(messages);
  });
}

function schedule(refresh, inbox) {
  refreshSnapshot ||= refresh;
  refreshAttention ||= inbox;
  if (refreshTimer) return;
  refreshTimer = setTimeout(() => {
    refreshTimer = undefined;
    const snapshotNow = refreshSnapshot;
    const attentionNow = refreshAttention;
    refreshSnapshot = refreshAttention = false;
    void perform(async () => {
      if (snapshotNow) await snapshot();
      if (attentionNow) await attention();
    });
  },250);
}

function event(data) {
  if (data.type === "resync") {
    epoch = data.epoch;
    seq = data.seq;
    schedule(true,true);
    return;
  }
  const update = data.event;
  if (!update || update.seq <= seq) return;
  seq = update.seq;
  if (update.chat === chat) {
    if (update.type === "chat_delta") {
      const prior = messages.find(message => message.key === update.key);
      if (prior) prior.text += update.delta;
      else messages.push({ key:update.key,role:update.role || "assistant",text:update.delta });
      drawMessages();
    } else if (["chat_item","chat_state"].includes(update.type)) {
      schedule(true,update.type === "chat_state");
    }
  }
  if (["attention_changed","media_updated","room_changed"].includes(update.type)) {
    schedule(update.type === "room_changed",true);
  }
}

async function connect() {
  if (!auth) return;
  const attempt = ++generation;
  const credentials = auth;
  let ticket;
  try { ({ticket} = await api("/ws-ticket",{})); }
  catch (error) {
    if (attempt === generation && auth) reconnect = setTimeout(() => void perform(connect), 2000);
    throw error;
  }
  if (attempt !== generation || credentials !== auth) return;
  const query = new URLSearchParams({since:String(seq),epoch});
  const url = "wss://" + location.host + "/ws?" + query;
  socket = new WebSocket(url,["agent-hud-v1","ticket." + ticket,"fp." + credentials.fingerprint]);
  socket.onopen = () => { notice(""); connection("remote_connected"); };
  socket.onmessage = message => { if (attempt === generation) event(JSON.parse(message.data)); };
  socket.onclose = () => {
    if (attempt !== generation || !auth) return;
    socket = undefined;
    connection("remote_reconnecting");
    reconnect = setTimeout(() => void perform(connect),1500);
  };
}

async function start() {
  byId("pairing").hidden = true;
  byId("console").hidden = false;
  connection("remote_reconnecting");
  await snapshot();
  await attention();
  await connect();
}

async function perform(action) {
  notice("");
  try { await action(); } catch (error) { notice(error instanceof Error ? error.message : t("remote_failed")); }
}

async function stop(id) {
  if (id) await api("/chat/stop",{chat:id});
}

async function diff() {
  if (!room) return;
  const query = new URLSearchParams({room});
  if (chat) query.set("chat",chat);
  const data = await api("/diff/summary?" + query);
  byId("diff-summary").textContent = [data.status,data.stat].filter(Boolean).join("\n\n");
}

const pair = byId("pair");
const invite = new URLSearchParams(location.hash.slice(1));
pair.elements.code.value = invite.get("code") || "";
pair.elements.fingerprint.value = invite.get("fp") || "";
if (location.hash) history.replaceState(null,"",location.pathname);
pair.addEventListener("submit", event => {
  event.preventDefault();
  void perform(async () => {
    const form = new FormData(pair);
    const fingerprint = String(form.get("fingerprint")).replaceAll(":","").trim().toLowerCase();
    const identity = await api("/identity",undefined,false);
    if (identity.fingerprint !== fingerprint) throw new Error(t("remote_pin_mismatch"));
    auth = await api("/pair", {code:String(form.get("code")).trim(), name:form.get("name"), fingerprint},false);
    sessionStorage.setItem(storage,JSON.stringify(auth));
    pair.reset();
    await start();
  });
});

byId("show-inbox").onclick = () => { tab("inbox"); void perform(attention); };
byId("show-chat").onclick = () => tab("chat-view");
byId("show-diff").onclick = () => { tab("diff"); void perform(diff); };
byId("refresh-diff").onclick = () => void perform(diff);
byId("room").onchange = event => { room = event.target.value; chat = ""; void perform(snapshot); };
byId("chat").onchange = event => { chat = event.target.value; void perform(snapshot); };
byId("stop").onclick = () => void perform(() => stop(chat));
const send = byId("send");
let pendingSend;
send.addEventListener("submit", event => {
  event.preventDefault();
  const text = send.elements.text.value;
  const id = chat;
  if (!pendingSend || pendingSend.chat !== id || pendingSend.text !== text) pendingSend = {chat:id,text,request:crypto.randomUUID()};
  const submit = send.querySelector("button:not([type])");
  submit.disabled = true;
  void perform(async () => {
    await api("/chat/send",pendingSend);
    if (send.elements.text.value === text) send.reset();
    pendingSend = null;
    schedule(true,false);
  }).finally(() => { submit.disabled = false; });
});

const Speech = window.SpeechRecognition || window.webkitSpeechRecognition;
if (Speech) {
  const button = byId("dictate");
  button.hidden = false;
  button.onclick = () => {
    try {
      const recorder = new Speech();
      recorder.lang = document.documentElement.lang;
      recorder.onresult = event => {
        send.elements.text.value += " " + event.results[0][0].transcript;
      };
      recorder.onerror = () => notice(t("remote_voice_unavailable"));
      recorder.start();
    } catch { notice(t("remote_voice_unavailable")); }
  };
}
tab("inbox");
if (invite.has("code")) showPairing();
else if (auth) void perform(start);
else showPairing();
if ("serviceWorker" in navigator) void navigator.serviceWorker.register("/sw.js").catch(() => {});
