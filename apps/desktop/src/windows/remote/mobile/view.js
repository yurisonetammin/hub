const language = navigator.language.toLowerCase();
const locale = language.startsWith("zh") ? "zh-CN" : language.startsWith("ja") ? "ja" : "en";
document.documentElement.lang = locale;
const words = await fetch("/locales/" + locale + ".json").then(r => r.json());
const SVG_NS = "http://www.w3.org/2000/svg";

export const byId = id => document.getElementById(id);
export const t = key => words["workspace." + key] ?? key;
export const el = (tag, text, cls) => {
  const node = document.createElement(tag);
  if (text != null) node.textContent = text;
  if (cls) node.className = cls;
  return node;
};
for (const node of document.querySelectorAll("[data-label]")) node.textContent = t(node.dataset.label);

export function renderRings(container, rings) {
  const circ = 2 * Math.PI * 10;
  container.replaceChildren(...(rings || []).map(ring => {
    const wrap = el("div", null, "quota-item");
    const svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("viewBox", "0 0 26 26");
    const bg = document.createElementNS(SVG_NS, "circle");
    bg.setAttribute("cx", "13"); bg.setAttribute("cy", "13"); bg.setAttribute("r", "10");
    bg.setAttribute("fill", "none"); bg.setAttribute("stroke", "#282b32"); bg.setAttribute("stroke-width", "2.4");
    const fg = document.createElementNS(SVG_NS, "circle");
    fg.setAttribute("cx", "13"); fg.setAttribute("cy", "13"); fg.setAttribute("r", "10");
    fg.setAttribute("fill", "none"); fg.setAttribute("stroke", ring.agent === "claude_code" ? "#d97757" : ring.agent === "codex" ? "#10a37f" : "#2fc26b");
    fg.setAttribute("stroke-width", "2.4"); fg.setAttribute("stroke-dasharray", String(circ));
    fg.setAttribute("stroke-dashoffset", String(circ * (1 - Math.max(0, Math.min(100, ring.value || 0)) / 100)));
    fg.setAttribute("transform", "rotate(-90 13 13)");
    svg.append(bg, fg);
    wrap.append(svg, el("small", ring.display));
    return wrap;
  }));
}

export function renderFilters(container, active, onPick) {
  const items = [["all", t("filter_all")], ["claude-code", "C"], ["codex", "X"], ["antigravity", "A"], ["deepseek", "D"]];
  container.replaceChildren(...items.map(([id, text]) => {
    const btn = el("button", text);
    btn.type = "button";
    btn.setAttribute("aria-pressed", String(active === id));
    btn.onclick = () => onPick(id);
    return btn;
  }));
}

export function renderTree(container, projects, filter, currentChat, onPickChat) {
  const nodes = [];
  for (const project of projects || []) {
    const chats = (project.chats || []).filter(c => filter === "all" || (c.engine || "").startsWith(filter.split("-")[0]));
    if (!chats.length && filter !== "all") continue;
    nodes.push(el("div", project.name, "tree-proj"));
    for (const chat of chats) {
      const btn = el("button", null, "session-row");
      btn.type = "button";
      btn.dataset.current = String(chat.id === currentChat);
      const dot = el("span", null, "eng-dot");
      dot.dataset.engine = chat.engine || "codex";
      btn.append(dot, el("span", chat.name, "title"));
      if (chat.pending) btn.append(el("span", t("request_count").replace("{{count}}", "1"), "req-badge"));
      btn.onclick = () => onPickChat(chat.room, chat.id);
      nodes.push(btn);
    }
  }
  container.replaceChildren(...nodes);
}

export function renderMessages(container, messages) {
  const nearEnd = container.scrollHeight - container.scrollTop - container.clientHeight < 90;
  container.replaceChildren(...(messages || []).map(msg => {
    if (msg.role === "user") return el("div", msg.text, "bubble-user");
    const art = el("article", null, "turn-assistant");
    art.append(el("div", msg.text, "turn-body"));
    return art;
  }));
  if (nearEnd) container.scrollTop = container.scrollHeight;
}

export function renderApprovalCard(item, resolve, stop) {
  const card = el("article", null, "card-approval");
  card.dataset.risk = String(Boolean(item.approval?.high_risk || item.desktopOnly));
  card.append(el("strong", [item.project, item.roomName, item.bot].filter(Boolean).join(" · ")));
  card.append(el("pre", item.approval?.description ?? item.text ?? "", "cmd-pre"));
  if (item.desktopOnly) card.append(el("p", t("remote_desktop_required"), "muted"));
  const kind = item.approval?.kind;
  const needsAnswer = ["question", "elicitation", "plan"].includes(kind) || item.kind === "workflow_gate";
  const answer = needsAnswer ? document.createElement("textarea") : null;
  if (answer) { answer.maxLength = 4000; answer.placeholder = t("remote_answer"); card.append(answer); }
  const bar = el("div", null, "approval-actions");
  const denyBtn = el("button", t(item.kind === "workflow_gate" ? "workflow_abort" : "inbox_deny"), "btn-deny");
  denyBtn.type = "button";
  denyBtn.onclick = () => resolve(item, false, answer?.value);
  bar.append(denyBtn);
  if (!item.desktopOnly && item.approval?.allow !== false) {
    const allowBtn = el("button", t(item.kind === "media_draft" ? "media_submit" : item.kind === "workflow_gate" ? "workflow_release" : "inbox_allow"), "btn-allow");
    allowBtn.type = "button";
    allowBtn.onclick = () => resolve(item, true, answer?.value);
    bar.append(allowBtn);
  }
  if (item.kind === "managed_approval") {
    const stopBtn = el("button", t("remote_stop"), "btn-stop");
    stopBtn.type = "button";
    stopBtn.onclick = () => stop(item.id);
    bar.append(stopBtn);
  }
  card.append(bar);
  return card;
}
