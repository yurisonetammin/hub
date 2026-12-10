export const name = "agent-hud-windows-delivery";
export const inject = ["agents"];

export function apply(ctx) {
  const open = new Set();
  const handing = new Set();
  const pending = new Map();
  const host = String(process.pid);
  const hostFile = mailPath("hosts", host + ".json");
  let models;
  let catalogAt = 0;
  // A Harness that turned out to have no session-only model selector:
  // known once a session was made for it, and remembered while this Harness
  // runs, so that no second empty session is made (agenthub 339d00e7).
  let selectorMissing = false;

  function agents() {
    const list = ctx.agents?.list?.();
    return Array.isArray(list) ? list.filter((agent) => validId(agent?.id) && !agent.parent) : [];
  }

  const controller = () => ctx.get?.("sessionController");
  const defaults = () => ctx.get?.("agentDefaultModel");
  const running = (agent) => agent?.status === "running" && Number.isSafeInteger(agent?.phase?.turn);
  const status = (agent) => pending.get(agent.id)?.values().next().value?.kind || (running(agent) ? "running" : "idle");

  function sameWorkspace(first, second) {
    const resolve = (value) => {
      const absolute = path.resolve(value);
      return process.platform === "win32" ? path.toNamespacedPath(absolute).toLowerCase() : absolute;
    };
    return resolve(first) === resolve(second);
  }

  async function catalog() {
    if (Date.now() - catalogAt < 300_000 || typeof controller()?.modelCatalog !== "function") return;
    catalogAt = Date.now();
    try {
      const entries = await controller().modelCatalog();
      const groups = Array.isArray(entries?.groups) ? entries.groups : [];
      models = {
        default: defaults()?.currentSelection?.() ?? entries?.default,
        groups: groups.map((group) => ({
          id: group.id,
          models: group.models?.map(({ id, name, supportedReasoningEfforts, defaultReasoningEffort }) => ({
            id, name, supportedReasoningEfforts: supportedReasoningEfforts ?? null, defaultReasoningEffort: defaultReasoningEffort ?? null,
          })) ?? [],
        })),
        defaultReasoningEffort: entries?.defaultReasoningEffort ?? null,
      };
    } catch {}
  }

  function presence() {
    const next = new Set();
    for (const agent of agents()) {
      next.add(agent.id);
      checkIn(agent.id, {
        status: status(agent), cwd: agent.cwd, title: agent.title || "DeepSeek Harness",
        turn: running(agent) ? String(agent.phase.turn) : null,
      });
    }
    for (const id of open) if (!next.has(id)) stopCheckIn(id);
    open.clear();
    for (const id of next) open.add(id);
    if (typeof controller()?.create === "function") {
      write(hostFile, { at: Date.now(), version: 1, models, desktop: process.argv.some((arg) => /dsh-desktop-host[\\/]/i.test(arg)) });
    }
  }

  async function submit(sessionId, prompt, mode) {
    return controller().prompt(
      { requestId: prompt.id, sessionId, mode, content: [{ type: "text", text: prompt.text }] },
      new AbortController().signal,
    );
  }

  async function hand(agent, prompt) {
    try {
      const steer = prompt.mode === "steer";
      if (steer && (pending.has(agent.id) || !running(agent))) {
        prompt.report({ refused: "No eligible turn is running." });
        return;
      }
      const turn = agent.phase?.turn;
      if (prompt.model) await chooseModel(agent.id, prompt.model);
      const response = await submit(agent.id, prompt, steer ? "steer" : "queue");
      if (response?.accepted === false) { prompt.report({ refused: "DeepSeek Harness refused the prompt." }); return; }
      const latest = steer ? agents().find((value) => value.id === agent.id) : undefined;
      const steeredInto = steer && running(latest) && latest.phase.turn === turn ? String(turn) : undefined;
      prompt.report({ startedAt: Date.now(), steeredInto });
    } catch {
      prompt.report({ refused: "DeepSeek Harness rejected the prompt." });
    } finally {
      handing.delete(agent.id);
    }
  }

  async function chooseModel(sessionId, model) {
    if (!model) return;
    if (typeof controller()?.selectModel !== "function") {
      selectorMissing = true;
      throw new Error("This DeepSeek Harness exposes no session-only model selector.");
    }
    await withDefaults(() => controller().selectModel({ sessionId, ...model }));
  }

  async function chooseEffort(sessionId, effort) {
    if (typeof effort !== "string" || !effort) return;
    const set = controller()?.setReasoningEffort;
    if (typeof set !== "function") return;
    await withDefaults(() => set.call(controller(), { sessionId, effort }).catch(() => {}));
  }

  // A choice made for one session leaves the client's own defaults alone:
  // what the person had selected is put back for the next session.
  async function withDefaults(action) {
    const choice = defaults()?.currentSelection?.();
    try {
      await action();
    } finally {
      if (choice && typeof defaults()?.saveSelection === "function") {
        await Promise.resolve(defaults().saveSelection(choice)).catch(() => {});
      }
    }
  }

  // What the live catalog offers for one session-only choice, where this
  // host has reported one; an unreported catalog leaves it to Agent HUD.
  const offered = (model) => {
    const row = models?.groups?.find((group) => group.id === model?.provider)?.models?.find((entry) => entry.id === model?.model);
    return models ? Boolean(row) : true;
  };
  const effortOffered = (model, effort) => {
    const row = models?.groups?.find((group) => group.id === model?.provider)?.models?.find((entry) => entry.id === model?.model);
    return !Array.isArray(row?.supportedReasoningEfforts) || row.supportedReasoningEfforts.includes(effort);
  };

  async function startSession(prompt) {
    let sessionId;
    try {
      if (typeof prompt.cwd !== "string" || !path.isAbsolute(prompt.cwd)) throw new Error("Invalid workspace.");
      // Everything this host can take is checked before a session is made,
      // so a choice it cannot honour leaves no empty session behind.
      if (prompt.model) {
        if (selectorMissing || typeof controller()?.selectModel !== "function") {
          selectorMissing = true;
          prompt.report({ refused: "This DeepSeek Harness exposes no session-only model selector." });
          return;
        }
        if (!offered(prompt.model)) { prompt.report({ refused: "DeepSeek Harness does not offer the requested model." }); return; }
        if (typeof prompt.reasoningEffort === "string" && prompt.reasoningEffort && !effortOffered(prompt.model, prompt.reasoningEffort)) {
          prompt.report({ refused: "DeepSeek Harness does not offer that reasoning effort for this model." });
          return;
        }
      }
      const workspaces = ctx.get?.("workspaceRegistry")?.list?.();
      const workspace = Array.isArray(workspaces) && workspaces.find((workspace) =>
        typeof workspace?.path === "string" && sameWorkspace(workspace.path, prompt.cwd));
      const result = await controller().create(workspace?.id ? { workspaceId: workspace.id } : { cwd: prompt.cwd });
      sessionId = result?.sessionId;
      if (!validId(sessionId)) throw new Error("No session was returned.");
      prompt.report({ sessionId });
      try {
        await chooseModel(sessionId, prompt.model);
      } catch (error) {
        // The selector this Harness advertised turned out not to select a
        // session's model alone: remembered, so no second session is made.
        selectorMissing = true;
        throw error;
      }
      await chooseEffort(sessionId, prompt.reasoningEffort);
      const response = await submit(sessionId, prompt, "queue");
      if (response?.accepted === false) { prompt.report({ sessionId, refused: "The first prompt was refused." }); return; }
      prompt.report({ sessionId, startedAt: Date.now() });
    } catch {
      prompt.report({ sessionId, refused: "DeepSeek Harness rejected the session start." });
    }
  }

  // Ends the session's turn in progress through Harness's own `cancel`, as
  // its stop button does; messages queued after it stay queued. A stop that
  // names a turn ends only that one, and is refused when another turn runs,
  // so a stop never ends a turn its sender did not see.
  async function halt(agent, prompt) {
    const control = controller();
    if (typeof control?.cancel !== "function") {
      prompt.report({ refused: "This DeepSeek Harness host cannot stop a turn." });
      return;
    }
    const turn = running(agent) ? String(agent.phase.turn) : undefined;
    const named = typeof prompt.turn === "string" && prompt.turn !== "" ? prompt.turn : undefined;
    if (turn === undefined && !pending.has(agent.id)) {
      prompt.report({ refused: "No turn is in progress to stop." });
      return;
    }
    if (named !== undefined && named !== turn) {
      prompt.report({ refused: `Turn ${named} is no longer in progress. No turn was stopped.` });
      return;
    }
    try {
      const result = await control.cancel({ sessionId: agent.id });
      if (result?.accepted === false) { prompt.report({ refused: String(result?.reason ?? "refused") }); return; }
      // The turn it stopped is over, so nothing waits on an answer any more.
      pending.delete(agent.id);
      prompt.report({ stoppedAt: Date.now(), ...(turn === undefined ? {} : { stopped: turn }) });
    } catch (error) {
      prompt.report({ refused: String(error?.message ?? error) });
    } finally {
      handing.delete(agent.id);
    }
  }

  function poll() {
    if (typeof controller()?.prompt !== "function" && typeof controller()?.cancel !== "function") return;
    for (const agent of agents()) {
      if (handing.has(agent.id)) continue;
      const prompt = mailbox(agent.id);
      if (!prompt) continue;
      handing.add(agent.id);
      if (prompt.mode === "stop") void halt(agent, prompt);
      else void hand(agent, prompt);
    }
    if (typeof controller()?.create === "function") {
      const start = take(mailPath("starts", host));
      if (start) return startSession(start);
    }
  }

  for (const [event, kind] of [["user-questions/request", "waiting_input"], ["approval/request", "waiting_approval"]]) {
    ctx.on(event, async (request, next) => {
      const id = request?.agent?.id;
      if (!validId(id)) return next();
      const marker = { kind };
      const requests = pending.get(id) ?? new Set();
      requests.add(marker);
      pending.set(id, requests);
      try { return await next(); } finally {
        requests.delete(marker);
        if (!requests.size) pending.delete(id);
      }
    }, { prepend: true });
  }
  ctx.on("tools/execute", async (execution, next) => {
    const file = noteCall(execution?.agent?.id, execution?.name, execution?.arguments, execution?.callId);
    try { return await next(); } finally { if (file) remove(file); }
  });
  const stop = [repeat(presence, 5_000), repeat(catalog, 5_000), repeat(poll, 1_000)];
  stop.push(repeat(() => {
    prune(mailPath("starts", host));
    for (const id of open) prune(mailPath("prompts", id));
  }, 3_600_000));
  ctx.effect(() => () => {
    for (const cancel of stop) cancel();
    for (const id of open) stopCheckIn(id);
    remove(hostFile);
  });
}
