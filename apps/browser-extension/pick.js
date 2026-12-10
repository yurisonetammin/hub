(() => new Promise((resolve) => {
  const width = window.innerWidth;
  const height = window.innerHeight;
  const overlay = document.createElement("div");
  const shadow = overlay.attachShadow({mode: "closed"});
  const ink = document.createElement("canvas");
  const outline = document.createElement("div");
  const help = document.createElement("div");
  help.textContent = "Click element · Shift + drag area · Alt + drag mark · Enter review · Esc cancel";
  const target = document.createElement("select");
  target.setAttribute("aria-label", "Send to");
  for (const [value, label] of [["drawer", "HUD drawer"], ["workspace", "Project workbench"]]) {
    const option = document.createElement("option");
    option.value = value;
    option.textContent = label;
    target.append(option);
  }
  Object.assign(target.style, {
    position: "fixed", top: "48px", left: "50%", transform: "translateX(-50%)", zIndex: "1",
  });
  chrome.storage?.local.get("target").then((saved) => {
    target.value = saved.target === "workspace" ? "workspace" : "drawer";
  }).catch(() => {});
  target.addEventListener("change", () => chrome.storage?.local.set({target: target.value}));
  Object.assign(overlay.style, {
    position: "fixed", inset: "0", zIndex: "2147483647", cursor: "crosshair",
  });
  Object.assign(help.style, {
    position: "fixed", top: "12px", left: "50%", transform: "translateX(-50%)",
    background: "#0f172a", color: "#f8fafc", padding: "9px 13px", borderRadius: "8px",
    font: "13px system-ui", textAlign: "center", pointerEvents: "none",
  });
  Object.assign(outline.style, {
    position: "fixed", border: "2px solid #38bdf8", background: "#38bdf829",
    boxSizing: "border-box", pointerEvents: "none", display: "none",
  });
  Object.assign(ink.style, {position: "fixed", inset: "0", pointerEvents: "none"});
  ink.width = width;
  ink.height = height;
  shadow.append(outline, ink, help, target);
  document.documentElement.append(overlay);

  const strokes = [];
  let start;
  let gesture;
  let selected;
  let pressureLine;
  const pen = ink.getContext("2d");
  pen.lineWidth = 3;
  pen.strokeStyle = "#ff3d72";
  pen.lineCap = "round";
  pen.lineJoin = "round";
  const timeout = setTimeout(() => finish(null), 90000);

  function finish(result) {
    clearTimeout(timeout);
    window.removeEventListener("keydown", key, true);
    window.removeEventListener("resize", cancel);
    overlay.remove();
    // Give the browser compositor a frame without the selection overlay.
    setTimeout(() => resolve(result), 90);
  }

  function cancel() { finish(null); }
  function point(event) { return {x: event.clientX, y: event.clientY}; }

  function bounds(x1, y1, x2, y2) {
    const x = Math.max(0, Math.min(width - 1, Math.min(x1, x2)));
    const y = Math.max(0, Math.min(height - 1, Math.min(y1, y2)));
    return {
      x, y,
      width: Math.max(1, Math.min(width, Math.max(x1, x2)) - x),
      height: Math.max(1, Math.min(height, Math.max(y1, y2)) - y),
    };
  }

  function show(rect) {
    Object.assign(outline.style, {
      display: rect ? "block" : "none",
      left: `${rect?.x ?? 0}px`, top: `${rect?.y ?? 0}px`,
      width: `${rect?.width ?? 0}px`, height: `${rect?.height ?? 0}px`,
    });
  }

  function elementAt({x, y}) {
    overlay.style.pointerEvents = "none";
    const node = document.elementFromPoint(x, y);
    overlay.style.pointerEvents = "auto";
    if (!node) return undefined;
    const rect = node.getBoundingClientRect();
    return {node, rect: bounds(rect.left, rect.top, rect.right, rect.bottom)};
  }

  function key(event) {
    if (event.key !== "Enter" && event.key !== "Escape") return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (event.key === "Escape") {
      cancel();
      return;
    }
    const choice = selected || {rect: {x: 0, y: 0, width, height}};
    finish({rect: choice.rect, text: describe(choice.node), viewport: {width, height}, strokes, target: target.value});
  }

  overlay.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || event.composedPath().includes(target)) return;
    event.preventDefault();
    overlay.setPointerCapture(event.pointerId);
    start = point(event);
    gesture = event.altKey ? "mark" : event.shiftKey ? "area" : "element";
    if (gesture === "mark") {
      pressureLine = [start];
      if (strokes.length < 32) strokes.push(pressureLine);
      pen.beginPath();
      pen.moveTo(start.x, start.y);
    }
  });

  overlay.addEventListener("pointermove", (event) => {
    const position = point(event);
    if (gesture === "mark" && pressureLine.length < 512) {
      pressureLine.push(position);
      pen.lineTo(position.x, position.y);
      pen.stroke();
    } else if (gesture === "area") {
      show(bounds(start.x, start.y, position.x, position.y));
    } else if (!selected) {
      show(elementAt(position)?.rect);
    }
  });

  overlay.addEventListener("pointerup", (event) => {
    const end = point(event);
    if (gesture === "area") selected = {rect: bounds(start.x, start.y, end.x, end.y)};
    if (gesture === "element") selected = elementAt(end);
    gesture = undefined;
    show(selected?.rect);
  });
  overlay.addEventListener("pointercancel", () => { gesture = undefined; });
  overlay.addEventListener("wheel", (event) => event.preventDefault(), {passive: false});
  window.addEventListener("keydown", key, true);
  window.addEventListener("resize", cancel, {once: true});

  function describe(node) {
    const url = new URL(location.href);
    url.username = "";
    url.password = "";
    url.search = "";
    url.hash = "";
    const lines = ["Browser Inspector capture", `Page: ${document.title.slice(0, 180)}`, `URL: ${url.href.slice(0, 1200)}`];
    if (!node) return lines.join("\n");
    lines.push(`Selector: ${selector(node)}`);
    const sourceAttrs = ["data-source", "data-source-location", "data-locatorjs", "data-v-inspector", "data-component-path", "data-source-file", "data-source-line"];
    for (const name of sourceAttrs) {
      const value = node.closest(`[${name}]`)?.getAttribute(name);
      if (value) lines.push(`${name}: ${value.slice(0, 260)}`);
    }
    if (!node.closest("input,textarea,[contenteditable]")) {
      const text = node.innerText?.trim() ?? "";
      if (text) lines.push(`Visible text: ${text.slice(0, 1400)}`);
    }
    const markup = node.cloneNode(false);
    const visibleAttributes = new Set(["id", "class", "role", "type", "name", "alt", "aria-label"]);
    for (const attr of markup.getAttributeNames()) {
      if (!visibleAttributes.has(attr)) markup.removeAttribute(attr);
    }
    lines.push(`Element: ${markup.outerHTML.slice(0, 1800)}`);
    const css = getComputedStyle(node);
    const fields = ["display", "position", "width", "height", "margin", "padding", "gap", "color", "background-color", "font-family", "font-size", "font-weight", "line-height", "border", "border-radius", "box-shadow", "justify-content", "align-items"];
    lines.push("Computed styles:", ...fields.map((key) => `${key}: ${css.getPropertyValue(key)}`));
    return lines.join("\n");
  }

  function selector(node) {
    const parts = [];
    for (let current = node; current && parts.length < 6; current = current.parentElement) {
      if (current.id) {
        parts.unshift(`#${CSS.escape(current.id)}`);
        break;
      }
      const siblings = [...(current.parentElement?.children ?? [])]
        .filter((child) => child.localName === current.localName);
      const nth = siblings.length > 1 ? `:nth-of-type(${siblings.indexOf(current) + 1})` : "";
      parts.unshift(`${CSS.escape(current.localName)}${nth}`);
    }
    return parts.join(" > ").slice(0, 600);
  }
}))();
