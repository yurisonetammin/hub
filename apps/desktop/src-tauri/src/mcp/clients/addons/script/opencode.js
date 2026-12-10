const rows = (response) => Array.isArray(response) ? response : Array.isArray(response?.data) ? response.data : [];
const globalHandoffs = globalThis[Symbol.for("agent-hud.delivery.opencode")] ??= new Set();

async function server(input) {
  const client = input?.client;
  if (!client?.session) return {};
  const current = new Set();
  repeat(async () => {
    if (typeof client.session.status !== "function") return;
    const sessions = rows(await client.session.list()).filter((value) => validId(value?.id) && !value.parentID);
    const pending = await client.session.status();
    const status = pending?.data ?? pending;
    if (!status || typeof status !== "object") return;
    const next = new Set();
    for (const session of sessions.slice(0, 200)) {
      next.add(session.id);
      if (!current.has(session.id)) prune(mailPath("prompts", session.id));
      const busy = status[session.id] && status[session.id].type !== "idle";
      checkIn(session.id, { cwd: session.directory, title: session.title, status: busy ? "running" : "idle" });
      if (busy || globalHandoffs.has(session.id)) continue;
      globalHandoffs.add(session.id);
      try {
        const prompt = mailbox(session.id);
        if (!prompt) continue;
        try {
          const recent = rows(await client.session.messages({ path: { id: session.id }, query: { limit: 20 } }));
          const prior = recent.map((row) => row.info).filter((info) => info?.role === "user")
            .sort((a, b) => (b.time?.created ?? 0) - (a.time?.created ?? 0))[0];
          const extra = { ...(prior?.model ? { model: prior.model } : {}), ...(prior?.agent ? { agent: prior.agent } : {}) };
          const accepted = await client.session.promptAsync({ path: { id: session.id }, body: { ...extra, parts: [{ type: "text", text: prompt.text }] } });
          prompt.report(accepted?.error ? { refused: "OpenCode refused the prompt." } : { startedAt: Date.now() });
        } catch { prompt.report({ uncertainAt: Date.now() }); }
      } finally { globalHandoffs.delete(session.id); }
    }
    for (const id of current) if (!next.has(id)) stopCheckIn(id);
    current.clear();
    for (const id of next) current.add(id);
  }, 2_000);
  return {
    "tool.execute.before": async (call, output) => { noteCall(call?.sessionID, call?.tool, output?.args, call?.callID); },
    "tool.execute.after": async (call) => { clearCall(call?.callID); },
  };
}

function setup(ctx) {
  const workspace = ctx.location?.directory;
  if (!workspace) return;
  const current = new Set();
  const stop = repeat(async () => {
    const sessions = rows(await ctx.session.list({ directory: workspace, parentID: null, order: "desc", limit: 200 }));
    const next = new Set();
    for (const session of sessions) {
      if (!validId(session?.id) || session.parentID) continue;
      const live = await ctx.session.get({ sessionID: session.id });
      if (!live || live.parentID || live.location?.directory !== workspace) continue;
      next.add(session.id);
      if (!current.has(session.id)) prune(mailPath("prompts", session.id));
      const busy = (live.time?.busy ?? 0) > (live.time?.idle ?? 0);
      checkIn(session.id, { cwd: workspace, title: live.title, status: busy ? "running" : "idle" });
      if (busy || live.revert || globalHandoffs.has(session.id)) continue;
      globalHandoffs.add(session.id);
      try {
        const prompt = mailbox(session.id);
        if (!prompt) continue;
        try {
          await ctx.session.prompt({ sessionID: session.id, text: prompt.text, metadata: { agentHud: { message: prompt.id } }, delivery: "queue" });
          prompt.report({ startedAt: Date.now() });
        } catch { prompt.report({ uncertainAt: Date.now() }); }
      } finally { globalHandoffs.delete(session.id); }
    }
    for (const id of current) if (!next.has(id)) stopCheckIn(id);
    current.clear();
    for (const id of next) current.add(id);
  }, 2_000);
  return () => {
    stop();
    for (const id of current) stopCheckIn(id);
  };
}

const usesPluginHost = await import("@opencode/plugin").then(() => true, () => false);
export default usesPluginHost ? { id: "agent-hud-delivery", setup, server } : server;
export const AgentHUDDelivery = server;
