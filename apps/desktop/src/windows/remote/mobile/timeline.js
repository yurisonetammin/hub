const SVG_NS = "http://www.w3.org/2000/svg";

function colorFor(engine) {
  switch ((engine || "").toLowerCase()) {
    case "claude-code": return "#d97757";
    case "codex": return "#10a37f";
    case "antigravity": return "#2fc26b";
    case "deepseek": return "#4d8eff";
    case "user": return "#2589ff";
    default: return "#7892a8";
  }
}

function svgEl(tag, attrs = {}) {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
  return node;
}

export function renderTimeline(filtersNode, listNode, data, filter, setFilter, t, onJump) {
  const counts = data?.counts || { all: 0, relay: 0, error: 0 };
  const buttons = [
    ["all", t("tl_all").replace("{{count}}", counts.all)],
    ["relay", t("tl_relay").replace("{{count}}", counts.relay)],
    ["error", t("tl_error").replace("{{count}}", counts.error)],
  ].map(([id, text]) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.textContent = text;
    btn.setAttribute("aria-pressed", String(filter === id));
    btn.onclick = () => setFilter(id);
    return btn;
  });
  filtersNode.replaceChildren(...buttons);

  const lanes = data?.lanes || [];
  const laneIndex = new Map(lanes.map((lane, i) => [lane.id, i]));
  const laneX = id => 10 + Math.min(4, laneIndex.get(id) ?? 0) * 15;
  const rows = (data?.events || []).filter(ev => filter === "all" ? true : filter === "relay" ? ev.isRelay : ev.isError);
  if (!rows.length) {
    const p = document.createElement("p");
    p.className = "muted";
    p.textContent = t("tl_empty");
    listNode.replaceChildren(p);
    return;
  }

  listNode.replaceChildren(...rows.map((ev, idx) => {
    const row = document.createElement("div");
    row.className = "tl-row";
    const svg = svgEl("svg", { class: "tl-rail", viewBox: "0 0 80 58", preserveAspectRatio: "none" });
    for (const lane of lanes.slice(0, 5)) {
      const lx = laneX(lane.id);
      const attrs = { x1: lx, y1: 0, x2: lx, y2: 58, stroke: colorFor(lane.engine), "stroke-opacity": "0.35", "stroke-width": "1.6" };
      if (ev.kind === "subagent" && lane.id === ev.toLane) attrs["stroke-dasharray"] = "3 3";
      svg.append(svgEl("line", attrs));
    }
    const xf = laneX(ev.fromLane);
    const xt = laneX(ev.toLane);
    const color = colorFor(ev.engine);
    if (xf !== xt) {
      svg.append(svgEl("path", { d: `M ${xf} 12 C ${(xf + xt) / 2} 12 ${(xf + xt) / 2} 26 ${xt} 26`, fill: "none", stroke: color, "stroke-width": "1.7" }));
    }
    svg.append(svgEl("circle", { cx: xt, cy: 20, r: idx === rows.length - 1 ? 5 : 3.8, fill: color }));
    row.append(svg);

    const card = document.createElement("div");
    card.className = "tl-card";
    const head = document.createElement("div");
    head.className = "tl-head";
    const actor = document.createElement("strong");
    actor.textContent = ev.kind === "subagent" && ev.fromActor ? `${ev.fromActor} → ${ev.actor}` : ev.actor;
    const tm = document.createElement("time");
    tm.className = "muted";
    tm.textContent = ev.at > 1_000_000 ? new Date(ev.at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : "";
    head.append(actor, tm);
    const summary = document.createElement("div");
    summary.className = "muted";
    summary.textContent = ev.summary || "";
    card.append(head, summary);
    if (ev.chatId && ev.room) {
      const jump = document.createElement("button");
      jump.type = "button";
      jump.className = "subtle-btn";
      jump.textContent = "↳ " + t("tl_jump");
      jump.onclick = () => onJump(ev.room, ev.chatId);
      card.append(jump);
    }
    const state = document.createElement("div");
    state.className = "tl-state";
    state.dataset.tone = ev.isError ? "error" : ev.status === "completed" ? "done" : "wait";
    state.textContent = t("status_" + (ev.status || "completed")) || ev.status || "";
    card.append(state);
    row.append(card);
    return row;
  }));
}
