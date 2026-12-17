// Offline regression check. Run after building apps/desktop/dist, with Playwright and Edge available.
// The bridge only exchanges fixture data. No native window, client, or command is launched.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require("playwright");
const dist = path.resolve(__dirname, "../apps/desktop/dist");

function install() {
  const screen = { screen_id: "main", is_target: true, drawer_open: true, dock_side: "right", agent_filter: [] };
  const snapshot = {
    generated_at_ms: Date.now(), sessions: [], approvals: [], accounts: [], history: [], rules: [],
    screens: [screen], usage: { by_agent: [], by_model: [], daily: [], budget_ratio: 0, today_tokens: 0 },
    active_agents: [{ agent: "codex", instance_count: 1, confirmed: true, epoch: 1 }],
    config: {
      language: "zh-CN", dock_side: "right", hud_mode: "simple", appearance: "dark", theme: "obsidian",
      show_requests: true, show_messages: true, agent_order: [], surface_opacity: 1,
      motion_level: "reduced", living_bots: false, panel_sections: ["blocks"],
    },
  };
  const request = {
    id: "managed:a:1", rev: 1, source: "managed", agent: "codex", title: "校验结账逻辑",
    target: { chat: "a", project: "storefront", cwd: "E:/demo/storefront" },
    phase: "open", summary: "pnpm test checkout", kind: "tool", actions: ["allow_once", "deny"], risk: "high",
  };
  window.requests = [request];
  window.decisions = [];
  window.finished = () => {
    window.requests = [
      { ...request, phase: "finished", actions: [] },
      { ...request, id: "result:b:2:completed", source: "task", agent: "claude_code",
        phase: "finished", kind: "completed", summary: "结账测试通过", actions: [], seen: false },
    ];
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "hud-rail" }, currentWebview: { label: "hud-rail" } },
    transformCallback: () => 1, unregisterCallback() {}, convertFileSrc: s => s,
    async invoke(cmd, args) {
      if (cmd === "get_snapshot") return structuredClone(snapshot);
      if (cmd === "hud_attention_snapshot") return { items: structuredClone(window.requests) };
      if (cmd === "hud_attention_decide") {
        window.decisions.push(args);
        await new Promise(resolve => setTimeout(resolve, 120));
        request.phase = "unknown";
        return { phase: "unknown", writes: 0 };
      }
      if (cmd === "hud_attention_open") window.opened = args.id;
      return null;
    },
  };
}

async function run() {
  assert.ok(fs.existsSync(path.join(dist, "index.html")), "Build the desktop frontend first");
  const browser = await chromium.launch({ channel: "msedge", headless: true });
  try {
    const page = await browser.newPage({ viewport: { width: 360, height: 720 }, serviceWorkers: "block" });
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    page.setDefaultTimeout(8000);
    await page.route("**/*", route => {
      const url = new URL(route.request().url());
      const file = path.resolve(dist, url.pathname.slice(1) || "index.html");
      if (url.origin !== "https://hud.local" || !file.startsWith(dist + path.sep) || !fs.existsSync(file)) return route.abort();
      return route.fulfill({ path: file });
    });
    await page.addInitScript(install);
    await page.goto("https://hud.local/?view=rail");
    await page.getByText("1 待审", { exact: true }).waitFor();
    await page.getByText(/高风险操作/).waitFor();
    const allow = page.getByRole("button", { name: "允许一次", exact: true });
    await allow.evaluate(el => { el.click(); el.click(); });
    await page.getByText("回执未确认", { exact: true }).waitFor();
    assert.equal(await allow.count(), 0);
    assert.deepEqual(await page.evaluate(() => window.decisions.map(d => [d.id, d.expectedRev, d.action])),
      [["managed:a:1", 1, "allow_once"]]);
    await page.evaluate(() => window.finished());
    await page.getByText("结账测试通过").waitFor();
    const card = page.locator(".prism-card");
    assert.equal(await card.count(), 1);
    assert.match(await card.innerText(), /Claude Code/);
    assert.match(await card.innerText(), /storefront/);
    assert.ok(await card.evaluate(el => el.scrollWidth <= el.clientWidth));
    await page.getByRole("button", { name: "回到原会话" }).click();
    assert.equal(await page.evaluate(() => window.opened), "result:b:2:completed");
    assert.deepEqual(errors, []);
    console.log("HUD approval, uncertain receipt, completion and navigation passed");
  } finally {
    await browser.close();
  }
}
run().catch(err => { console.error(err); process.exitCode = 1; });
