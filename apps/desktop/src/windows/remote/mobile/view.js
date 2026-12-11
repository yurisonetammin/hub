const language = navigator.language.toLowerCase();
const locale = language.startsWith("zh") ? "zh-CN" : language.startsWith("ja") ? "ja" : "en";
document.documentElement.lang = locale;
const words = await fetch("/locales/" + locale + ".json").then(response => response.json());

export const byId = id => document.getElementById(id);
export const t = key => words["workspace." + key] ?? key;
export const label = (tag, value) => {
  const element = document.createElement(tag);
  element.textContent = value;
  return element;
};

for (const node of document.querySelectorAll("[data-label]")) node.textContent = t(node.dataset.label);

export function tab(id) {
  for (const [button, pane] of [["show-inbox","inbox"],["show-chat","chat-view"],["show-diff","diff"]]) {
    byId(pane).hidden = pane !== id;
    byId(button).setAttribute("aria-pressed", String(pane === id));
  }
}

export function options(select, rows, selected, placeholder) {
  const items = rows.map(row => {
    const option = label("option", row.name);
    option.value = row.id;
    return option;
  });
  if (placeholder) {
    const option = label("option", placeholder);
    option.value = "";
    items.unshift(option);
  }
  select.replaceChildren(...items);
  select.value = selected || "";
}

export function showAttention(items, resolve, stop) {
  byId("attention-count").textContent = items.length ? String(items.length) : "";
  const nodes = items.map(item => {
    const card = document.createElement("article");
    card.dataset.risk = String(Boolean(item.approval?.high_risk || item.desktopOnly));
    const kind = item.approval?.kind;
    const needsAnswer = kind === "question" || kind === "elicitation" || kind === "plan" || item.kind === "workflow_gate";
    card.append(label("strong", [item.project,item.roomName,item.bot].filter(Boolean).join(" · ")));
    card.append(label("p", item.approval?.description ?? item.text ?? ""));
    if (item.desktopOnly) {
      const notice = label("p", t("remote_desktop_required"));
      notice.className = "risk";
      card.append(notice);
    }
    const answer = needsAnswer ? document.createElement("textarea") : null;
    if (answer) {
      answer.setAttribute("aria-label", t("remote_answer"));
      answer.placeholder = t("remote_answer");
      answer.maxLength = 4000;
      card.append(answer);
    }
    const buttons = document.createElement("div");
    const button = (key, onClick) => {
      const control = label("button", t(key));
      control.type = "button";
      control.addEventListener("click", () => void onClick());
      buttons.append(control);
      return control;
    };
    const allowed = item.kind === "media_draft" ? "media_submit" : item.kind === "workflow_gate" ? "workflow_release"
      : needsAnswer ? "remote_answer" : "inbox_allow";
    if (!item.desktopOnly && item.approval?.allow !== false) {
      const approve = button(allowed, () => resolve(item, true, answer?.value));
      if (kind === "question") {
        approve.disabled = true;
        answer.addEventListener("input", () => { approve.disabled = !answer.value.trim(); });
      }
    }
    button(item.kind === "workflow_gate" ? "workflow_abort" : "inbox_deny", () => resolve(item, false, answer?.value));
    if (item.kind === "managed_approval") button("remote_stop", () => stop(item.id));
    card.append(buttons);
    return card;
  });
  byId("inbox").replaceChildren(...(nodes.length ? nodes : [label("p", t("inbox_empty"))]));
}

export function transcript(messages) {
  const target = byId("messages");
  const nearEnd = target.scrollHeight - target.scrollTop - target.clientHeight < 90;
  target.replaceChildren(...messages.map(message => {
    const row = document.createElement("article");
    row.dataset.role = message.role;
    row.append(label("pre", message.text));
    return row;
  }));
  if (nearEnd) target.scrollTop = target.scrollHeight;
}
